//! AssemblyAI, запасний шлях: upload → transcript → опитування. Один спільний агент — з'єднання не відкривається щоразу.
//! Те саме, що AssemblyAI.swift: перебір ключів, один повтор при збої зв'язку чи сервера.
use crate::history::Engine;
use crate::keys::key_tail;
use crate::time::{mono_now, ms_since};
use serde_json::{json, Map, Value};
use std::sync::OnceLock;
use std::time::Duration;

pub const API_BASE: &str = "https://api.assemblyai.com/v2";
const POLL_INTERVAL: f64 = 0.2;
const POLL_GIVE_UP: f64 = 120.0;

/// Спільний HTTP-агент: 30 с на запит, коди помилок не стають винятками (їх розбираємо самі).
pub fn agent() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .user_agent("Voice")
            // системний TLS (Windows — SChannel, Mac — Security.framework) і сертифікати з самої системи
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .into()
    })
}

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    NoKeys,
    KeysRejected,
    Network(String),
    Server(String),
    Failed(String),
    Timeout,
}

impl Failure {
    /// Коротко — для плашки.
    pub fn reason(&self) -> &'static str {
        match self {
            Failure::NoKeys => "Не налаштовано ключ",
            Failure::KeysRejected => "Ключі не працюють",
            Failure::Network(_) => "Немає зв'язку",
            Failure::Server(_) => "Помилка сервера",
            Failure::Failed(_) => "Не вдалося розпізнати",
            Failure::Timeout => "Сервер не встиг",
        }
    }
    /// Чи є сенс повторити пізніше самому (зв'язок, сервер), чи потрібна людина (ключі, сам звук).
    pub fn retryable(&self) -> bool {
        matches!(self, Failure::Network(_) | Failure::Server(_) | Failure::Timeout)
    }
    /// Подробиці — для журналу.
    pub fn detail(&self) -> String {
        match self {
            Failure::NoKeys => "keys.txt порожній або його немає".into(),
            Failure::KeysRejected => "усі ключі відхилено".into(),
            Failure::Network(s) | Failure::Server(s) | Failure::Failed(s) => s.clone(),
            Failure::Timeout => format!("немає результату за {} с", POLL_GIVE_UP as i64),
        }
    }
}

/// Слово з мітками часу (секунди від початку запису).
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

#[derive(Clone, Debug)]
pub struct Outcome {
    /// є лише при успіху ("" — нічого не почуто)
    pub text: Option<String>,
    pub failure: Option<Failure>,
    pub upload_ms: Option<i64>,
    pub create_ms: Option<i64>,
    pub wait_ms: Option<i64>,
    pub key_tail: Option<String>,
    pub transcript_id: Option<String>,
    pub words: Vec<Word>,
    pub engine: Engine,
}

impl Default for Outcome {
    fn default() -> Self {
        Outcome {
            text: None,
            failure: None,
            upload_ms: None,
            create_ms: None,
            wait_ms: None,
            key_tail: None,
            transcript_id: None,
            words: Vec::new(),
            engine: Engine::File,
        }
    }
}

enum StepError {
    /// 401/402/403 або «balance» → наступний ключ
    KeyRejected(String),
    /// збій зв'язку або 5xx → увесь ланцюжок ще раз (один раз)
    Transient(String, bool),
    Fatal(Failure),
}

/// Розпізнає WAV. Ключі — у порядку файлу, починаючи з `start_at` (останній, що спрацював).
/// `terms` — терміни словника (підказка keyterms_prompt). `note` — рядки для журналу.
pub fn transcribe(
    wav: &[u8],
    keys: &[String],
    start_at: usize,
    terms: &[String],
    language: &str,
    note: &dyn Fn(&str),
) -> Outcome {
    if keys.is_empty() {
        return Outcome { failure: Some(Failure::NoKeys), ..Outcome::default() };
    }
    let mut retried = false;
    let mut tried = 0;
    while tried < keys.len() {
        let key = &keys[(start_at + tried) % keys.len()];
        let mut out = Outcome { key_tail: Some(key_tail(key)), ..Outcome::default() };
        match pipeline(wav, key, terms, language, &mut out) {
            Ok(()) => return out,
            Err(StepError::KeyRejected(why)) => {
                note(&format!("ключ …{} не прийнято ({why}) — беру наступний", key_tail(key)));
                tried += 1;
            }
            Err(StepError::Transient(why, network)) => {
                if retried {
                    out.failure = Some(if network { Failure::Network(why) } else { Failure::Server(why) });
                    return out;
                }
                retried = true;
                note(&format!("збій ({why}) — повторюю ще раз"));
            }
            Err(StepError::Fatal(f)) => {
                out.failure = Some(f);
                return out;
            }
        }
    }
    Outcome { failure: Some(Failure::KeysRejected), ..Outcome::default() }
}

fn pipeline(wav: &[u8], key: &str, terms: &[String], language: &str, out: &mut Outcome) -> Result<(), StepError> {
    let mut t = mono_now();
    let u = send(
        agent()
            .post(format!("{API_BASE}/upload"))
            .config()
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .header("authorization", key)
            .header("content-type", "application/octet-stream")
            .send(wav),
        key,
    )?;
    out.upload_ms = Some(ms_since(t));
    let Some(audio_url) = u.get("upload_url").and_then(Value::as_str) else {
        return Err(StepError::Fatal(Failure::Server("немає upload_url у відповіді".into())));
    };

    t = mono_now();
    // мова — та, що обрана в налаштуваннях (без автовизначення: воно плутало українську з російською)
    let mut job = json!({
        "audio_url": audio_url,
        "speech_models": ["universal-2"],
        "language_code": language_code(language),
    });
    // Підказку словника (keyterms_prompt) universal-2 приймає лише для англійської — на українській і російській
    // це помилка 400. Словник однаково діє: заміни робляться після розпізнавання.
    if language_code(language) == "en" && !terms.is_empty() {
        job["keyterms_prompt"] = json!(terms);
    }
    let body = job.to_string();
    let c = send(
        agent()
            .post(format!("{API_BASE}/transcript"))
            .header("authorization", key)
            .header("content-type", "application/json")
            .send(body.as_bytes()),
        key,
    )?;
    out.create_ms = Some(ms_since(t));
    let Some(id) = c.get("id").and_then(Value::as_str).map(String::from) else {
        return Err(StepError::Fatal(Failure::Server("немає id у відповіді".into())));
    };
    out.transcript_id = Some(id.clone());

    t = mono_now();
    loop {
        std::thread::sleep(Duration::from_secs_f64(POLL_INTERVAL));
        let r = send(agent().get(format!("{API_BASE}/transcript/{id}")).header("authorization", key).call(), key)?;
        match r.get("status").and_then(Value::as_str) {
            Some("completed") => {
                out.wait_ms = Some(ms_since(t));
                out.text = Some(r.get("text").and_then(Value::as_str).unwrap_or("").trim().to_string());
                out.words = r
                    .get("words")
                    .and_then(Value::as_array)
                    .map(|ws| {
                        ws.iter()
                            .filter_map(|w| {
                                Some(Word {
                                    text: w.get("text")?.as_str()?.to_string(),
                                    start: w.get("start")?.as_f64()? / 1000.0,
                                    end: w.get("end")?.as_f64()? / 1000.0,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                return Ok(());
            }
            Some("error") => {
                out.wait_ms = Some(ms_since(t));
                let msg = r.get("error").and_then(Value::as_str).unwrap_or("невідома помилка").to_string();
                if msg.to_lowercase().contains("balance") {
                    return Err(StepError::KeyRejected(msg));
                }
                return Err(StepError::Fatal(Failure::Failed(msg)));
            }
            _ => {
                if mono_now() - t > POLL_GIVE_UP {
                    out.wait_ms = Some(ms_since(t));
                    return Err(StepError::Fatal(Failure::Timeout));
                }
            }
        }
    }
}

/// Код мови для AssemblyAI: "uk" (типово), "en" чи "ru".
pub fn language_code(language: &str) -> &'static str {
    match language {
        "en" => "en",
        "ru" => "ru",
        _ => "uk",
    }
}

fn send(
    result: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    key: &str,
) -> Result<Map<String, Value>, StepError> {
    let mut resp = result.map_err(|e| StepError::Transient(e.to_string(), true))?;
    let code = resp.status().as_u16();
    let data = resp.body_mut().read_to_vec().map_err(|e| StepError::Transient(e.to_string(), true))?;
    if !(200..=299).contains(&code) {
        // ключ у тексті помилки не лишаємо — лише хвіст
        let text = String::from_utf8_lossy(&data[..data.len().min(600)]).replace(key, &format!("…{}", key_tail(key)));
        if [401, 402, 403].contains(&code) || text.to_lowercase().contains("balance") {
            return Err(StepError::KeyRejected(format!("HTTP {code}")));
        }
        if code >= 500 {
            return Err(StepError::Transient(format!("HTTP {code}"), false));
        }
        return Err(StepError::Fatal(Failure::Server(format!("HTTP {code}: {text}"))));
    }
    match serde_json::from_slice::<Value>(&data) {
        Ok(Value::Object(o)) => Ok(o),
        _ => Err(StepError::Fatal(Failure::Server(format!("незрозуміла відповідь (HTTP {code})")))),
    }
}

/// Запит без ключа: сервер відповість 401, але з'єднання лишається у спільному агенті для справжніх запитів.
pub fn warm_connection() {
    std::thread::spawn(|| {
        let _ = agent()
            .get(format!("{API_BASE}/transcript?limit=1"))
            .config()
            .timeout_global(Some(Duration::from_secs(10)))
            .build()
            .call()
            .map(|mut r| r.body_mut().read_to_vec());
    });
}

/// Чи приймає AssemblyAI ключ: Some(true) — так, Some(false) — ні (401/403), None — не з'ясували.
pub fn check_key(key: &str) -> Option<bool> {
    let mut r = agent()
        .get(format!("{API_BASE}/transcript?limit=1"))
        .config()
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .header("authorization", key)
        .call()
        .ok()?;
    let code = r.status().as_u16();
    let _ = r.body_mut().read_to_vec();
    if (200..=299).contains(&code) {
        Some(true)
    } else if code == 401 || code == 403 {
        Some(false)
    } else {
        None
    }
}
