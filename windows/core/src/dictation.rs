//! Dictation API (AssemblyAI) — модель, зроблена саме для диктовки. Звук іде на сервер уже під час запису
//! (сирий PCM у тілі одного HTTP-запиту, частинами), тож після «стоп» текст приходить за частку секунди.
//! Запис довший за 2 хвилини (ліміт сервера для такого режиму) іде цілим файлом після «стоп».
//! Те саме, що Dictation.swift.
use crate::aai::agent;
use std::io::Read;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const DICTATION_HOST: &str = "https://dictation.assemblyai.com";
/// Російська або англійська: Dictation не знає української (українська йде файлом через /v2/transcript, див. aai.rs).
/// Дослівний текст: їхнє переписування мовною моделлю («fast» — найшвидше) викидає «окей» і подібне, його не беремо.
/// Підказку словника теж не шлемо: на записах вона вписувала терміни туди, де їх не казали; словник діє замінами.
fn dictation_config(language: &str) -> String {
    let code = if language == "en" { "en" } else { "ru" };
    format!(r#"{{"language_codes": ["{code}"], "rewrite_mode": "fast", "sample_rate": 16000, "channels": 1}}"#)
}

/// Чи вміє цю мову Dictation (звук на сервер під час запису): російська й англійська — так, українська — ні.
pub fn dictation_language(language: &str) -> bool {
    language == "ru" || language == "en"
}
const WAV_RATE: usize = 16000;

/// Скільки чекати цілий файл: довгий запис і вантажиться довше.
pub fn dictation_deadline(audio_s: f64) -> f64 {
    8.0 + audio_s / 10.0
}

fn boundary() -> String {
    format!("voice-{:016x}{:016x}", fastrand::u64(..), fastrand::u64(..))
}

fn multipart_head(boundary: &str, audio_type: &str, language: &str) -> Vec<u8> {
    let config = dictation_config(language);
    format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"config\"\r\nContent-Type: application/json\r\n\r\n\
         {config}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"audio\"; filename=\"voice\"\r\n\
         Content-Type: {audio_type}\r\n\r\n"
    )
    .into_bytes()
}

fn multipart_tail(boundary: &str) -> Vec<u8> {
    format!("\r\n--{boundary}--\r\n").into_bytes()
}

/// Текст із відповіді або причина, чому його немає.
fn answer(result: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<String, String> {
    let mut resp = result.map_err(|e| e.to_string())?;
    let code = resp.status().as_u16();
    let data = resp.body_mut().read_to_vec().map_err(|e| e.to_string())?;
    let o: Option<serde_json::Value> = serde_json::from_slice(&data).ok();
    if code == 200 {
        if let Some(text) = o.as_ref().and_then(|o| o.get("text")).and_then(|t| t.as_str()) {
            return Ok(text.trim().to_string());
        }
    }
    let msg = o
        .as_ref()
        .and_then(|o| o.get("detail").or_else(|| o.get("error")))
        .map(|v| match v {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default();
    Err(format!("HTTP {code} {}", msg.chars().take(200).collect::<String>()))
}

/// Готовий запис одним запитом (до 20 хвилин). `language` — "ru" чи "en". Блокує — кликати не з потоку інтерфейсу.
pub fn dictate(wav: &[u8], key: &str, language: &str, timeout_s: f64) -> Result<String, String> {
    let b = boundary();
    let mut body = multipart_head(&b, "audio/wav", language);
    body.extend_from_slice(wav);
    body.extend_from_slice(&multipart_tail(&b));
    answer(
        agent()
            .post(format!("{DICTATION_HOST}/v1/transcribe"))
            .config()
            .timeout_global(Some(Duration::from_secs_f64(timeout_s)))
            .build()
            .header("authorization", key)
            .header("content-type", format!("multipart/form-data; boundary={b}"))
            .send(&body[..]),
    )
}

enum Piece {
    Audio(Vec<u8>),
    /// «стоп»: дописати кінець тіла
    Close,
    /// скасувати: обірвати запит (обірваний не оплачується)
    Abort,
}

/// Тіло запиту, що читається з каналу: шматки звуку, поки не прийде «стоп» чи «скасувати».
struct ChannelBody {
    rx: Receiver<Piece>,
    buf: Vec<u8>,
    pos: usize,
    tail: Vec<u8>,
    done: bool,
}

impl Read for ChannelBody {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        loop {
            if self.pos < self.buf.len() {
                let n = out.len().min(self.buf.len() - self.pos);
                out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
                self.pos += n;
                return Ok(n);
            }
            if self.done {
                return Ok(0);
            }
            match self.rx.recv() {
                Ok(Piece::Audio(d)) => {
                    self.buf = d;
                    self.pos = 0;
                }
                Ok(Piece::Close) => {
                    self.buf = std::mem::take(&mut self.tail);
                    self.pos = 0;
                    self.done = true;
                }
                Ok(Piece::Abort) | Err(_) => {
                    return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "скасовано"));
                }
            }
        }
    }
}

#[derive(Default)]
struct Shared {
    answer: Option<Result<String, String>>,
    closing: bool,
    overflowed: bool,
    audio_bytes: usize,
}

/// Dictation під час запису: один запит на диктовку, тіло — звук, що надходить із мікрофона.
pub struct LiveDictation {
    pub key: String,
    tx: Sender<Piece>,
    shared: Arc<(Mutex<Shared>, Condvar)>,
}

impl LiveDictation {
    /// Ліміт сервера для звуку, що надходить під час запису, — 120 с; беремо із запасом.
    pub const MAX_SECONDS: f64 = 115.0;

    /// Відкриває запит одразу; звук, що прийде, піде в тіло. `language` — "ru" чи "en".
    pub fn start(key: &str, language: &str) -> LiveDictation {
        let (tx, rx) = channel::<Piece>();
        let shared = Arc::new((Mutex::new(Shared::default()), Condvar::new()));
        let b = boundary();
        let head = multipart_head(&b, "audio/pcm", language);
        let body = ChannelBody { rx, buf: head, pos: 0, tail: multipart_tail(&b), done: false };
        let key_owned = key.to_string();
        let sh = shared.clone();
        std::thread::Builder::new()
            .name("voice.dictation".into())
            .spawn(move || {
                let mut body = body;
                let r = agent()
                    .post(format!("{DICTATION_HOST}/v1/transcribe/live"))
                    .config()
                    .timeout_global(Some(Duration::from_secs_f64(Self::MAX_SECONDS + 60.0)))
                    .build()
                    .header("authorization", &key_owned)
                    .header("content-type", format!("multipart/form-data; boundary={b}"))
                    .send(ureq::SendBody::from_reader(&mut body));
                let a = answer(r);
                give(&sh, a);
            })
            .ok();
        LiveDictation { key: key.to_string(), tx, shared }
    }

    /// Шматок звуку (16 кГц моно 16 біт, little-endian) — з потоку мікрофона.
    pub fn feed(&self, pcm: &[u8]) {
        let (m, _) = &*self.shared;
        let Ok(mut s) = m.lock() else { return };
        if s.closing || s.overflowed {
            return;
        }
        if (s.audio_bytes + pcm.len()) as f64 / (WAV_RATE * 2) as f64 > Self::MAX_SECONDS {
            s.overflowed = true;
            drop(s);
            give(&self.shared, Err("запис довший за 2 хв".into()));
            let _ = self.tx.send(Piece::Abort);
            return;
        }
        s.audio_bytes += pcm.len();
        drop(s);
        let _ = self.tx.send(Piece::Audio(pcm.to_vec()));
    }

    /// «Стоп»: дослати кінець і чекати тексту не довше `timeout_s`. Блокує — кликати з робочого потоку.
    pub fn finish(&self, timeout_s: f64) -> Result<String, String> {
        let (m, cv) = &*self.shared;
        if let Ok(mut s) = m.lock() {
            s.closing = true;
        }
        let _ = self.tx.send(Piece::Close);
        let deadline = std::time::Instant::now() + Duration::from_secs_f64(timeout_s);
        let mut s = m.lock().map_err(|_| "збій".to_string())?;
        loop {
            if let Some(a) = s.answer.clone() {
                return a;
            }
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                drop(s);
                let _ = self.tx.send(Piece::Abort);
                return Err(format!("не відповів за {} с", timeout_s as i64));
            }
            s = cv.wait_timeout(s, left).map_err(|_| "збій".to_string())?.0;
        }
    }

    /// Esc, тиша, вихід: текст не потрібен — обірвати (не оплачується).
    pub fn cancel(&self) {
        if let Ok(mut s) = self.shared.0.lock() {
            s.closing = true;
        }
        let _ = self.tx.send(Piece::Abort);
    }
}

/// Запам'ятати відповідь (лише першу) і розбудити того, хто чекає.
fn give(shared: &Arc<(Mutex<Shared>, Condvar)>, a: Result<String, String>) {
    let (m, cv) = &**shared;
    if let Ok(mut s) = m.lock() {
        if s.answer.is_none() {
            s.answer = Some(a);
        }
    }
    cv.notify_all();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_language() {
        let head = String::from_utf8(multipart_head("b", "audio/wav", "en")).unwrap();
        assert!(head.contains(r#""language_codes": ["en"]"#));
        let head = String::from_utf8(multipart_head("b", "audio/pcm", "ru")).unwrap();
        assert!(head.contains(r#""language_codes": ["ru"]"#));
        assert!(dictation_language("en") && dictation_language("ru") && !dictation_language("uk"));
    }
}
