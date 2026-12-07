//! Історія диктовок — history.jsonl, як на Mac: кожна зміна дописує новий рядок з тим самим id (чинний — останній),
//! звук кожної диктовки — audio/<id>.wav. Файл ущільнюється, коли рядків набагато більше, ніж диктовок.
use crate::time::{file_stamp, iso, parse_iso, Stamp};
use serde_json::{json, Map, Value};
use std::io::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntryStatus {
    /// іде запис (якщо програма впала — при старті стане failed)
    Recording,
    /// розпізнається
    Transcribing,
    /// вставлено під курсор
    Pasted,
    /// лише в буфері (вставити не вийшло) або розпізнано повтором на прохання
    Copied,
    /// розпізнано пізніше, само (після збою) — текст тільки в історії
    Ready,
    /// не вдалося — звук збережено, можна повторити
    Failed,
    /// розпізнано, але тиша
    Empty,
    /// скасовано Esc — звук збережено
    Cancelled,
    /// коротше 0,3 с — не показуємо
    Discarded,
}

impl EntryStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Recording => "recording",
            Self::Transcribing => "transcribing",
            Self::Pasted => "pasted",
            Self::Copied => "copied",
            Self::Ready => "ready",
            Self::Failed => "failed",
            Self::Empty => "empty",
            Self::Cancelled => "cancelled",
            Self::Discarded => "discarded",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "recording" => Self::Recording,
            "transcribing" => Self::Transcribing,
            "pasted" => Self::Pasted,
            "copied" => Self::Copied,
            "ready" => Self::Ready,
            "failed" => Self::Failed,
            "empty" => Self::Empty,
            "cancelled" => Self::Cancelled,
            "discarded" => Self::Discarded,
            _ => return None,
        })
    }
}

/// Чим розпізнано: Dictation чи запасним шляхом — файлом через /v2/transcript.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Dictation,
    File,
}

impl Engine {
    pub fn as_str(self) -> &'static str {
        match self {
            Engine::Dictation => "dictation",
            Engine::File => "file",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Engine::Dictation => "Dictation",
            Engine::File => "файлом",
        }
    }
    /// Ціна AssemblyAI, $ за годину звуку.
    pub fn price_per_hour(self) -> f64 {
        match self {
            Engine::Dictation => 0.62,
            Engine::File => 0.15,
        }
    }
    pub fn cost(self, seconds: f64) -> f64 {
        seconds * self.price_per_hour() / 3600.0
    }
}

/// AssemblyAI дає новому акаунту один раз; кредити не згорають.
pub const FREE_CREDIT_USD: f64 = 50.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub ts: Stamp,
    pub status: EntryStatus,
    pub audio_s: f64,
    pub audio_file: Option<String>,
    pub text: Option<String>,
    pub error: Option<String>,
    pub retryable: bool,
    pub attempts: i64,
    pub app_name: Option<String>,
    /// На Mac — bundle id, на Windows — шлях до .exe програми, куди диктували.
    pub app_bundle: Option<String>,
    pub total_ms: Option<i64>,
    pub key_tail: Option<String>,
    pub transcript_id: Option<String>,
    pub engine: Option<String>,
    /// скільки це коштувало в AssemblyAI (усі спроби); None — диктовка до підрахунку
    pub cost_usd: Option<f64>,
    pub updated: Stamp,
}

impl Entry {
    pub fn new(id: String, ts: Stamp, status: EntryStatus) -> Entry {
        Entry {
            id,
            ts,
            status,
            audio_s: 0.0,
            audio_file: None,
            text: None,
            error: None,
            retryable: false,
            attempts: 0,
            app_name: None,
            app_bundle: None,
            total_ms: None,
            key_tail: None,
            transcript_id: None,
            engine: None,
            cost_usd: None,
            updated: ts,
        }
    }

    pub fn has_text(&self) -> bool {
        self.text.as_deref().is_some_and(|t| !t.is_empty())
    }
    pub fn words(&self) -> usize {
        self.text.as_deref().map(|t| t.split_whitespace().count()).unwrap_or(0)
    }
    pub fn has_audio(&self) -> bool {
        self.audio_file.as_deref().is_some_and(|f| std::path::Path::new(f).exists())
    }
    pub fn busy(&self) -> bool {
        matches!(self.status, EntryStatus::Recording | EntryStatus::Transcribing)
    }
    /// Старі диктовки (до підрахунку) йшли файлом: платна лише та, що розпізналась.
    pub fn cost(&self) -> f64 {
        self.cost_usd.unwrap_or(if self.has_text() { Engine::File.cost(self.audio_s) } else { 0.0 })
    }

    pub fn to_json(&self) -> String {
        let r2 = |v: f64| (v * 100.0).round() / 100.0;
        let r6 = |v: f64| (v * 1e6).round() / 1e6;
        // порядок полів — як на Mac (serde_json без preserve_order сортує, тому збираємо рядок самі)
        let fields: [(&str, Value); 17] = [
            ("id", json!(self.id)),
            ("ts", json!(iso(&self.ts))),
            ("status", json!(self.status.as_str())),
            ("audio_s", json!(r2(self.audio_s))),
            ("audio_file", json!(self.audio_file)),
            ("text", json!(self.text)),
            ("error", json!(self.error)),
            ("retryable", json!(self.retryable)),
            ("attempts", json!(self.attempts)),
            ("app_name", json!(self.app_name)),
            ("app_bundle", json!(self.app_bundle)),
            ("total_ms", json!(self.total_ms)),
            ("key_tail", json!(self.key_tail)),
            ("transcript_id", json!(self.transcript_id)),
            ("engine", json!(self.engine)),
            ("cost_usd", json!(self.cost_usd.map(r6))),
            ("updated", json!(iso(&self.updated))),
        ];
        let items: Vec<String> = fields.iter().map(|(k, v)| format!("{}: {}", json!(k), v)).collect();
        format!("{{{}}}", items.join(", "))
    }

    pub fn from_json(o: &Map<String, Value>) -> Option<Entry> {
        let ts = o.get("ts")?.as_str().and_then(parse_iso)?;
        let s = |k: &str| o.get(k).and_then(|v| v.as_str()).map(String::from);
        let file = s("audio_file");
        let id = s("id")
            .or_else(|| {
                file.as_deref().and_then(|f| {
                    std::path::Path::new(f).file_stem().map(|x| x.to_string_lossy().into_owned())
                })
            })
            .unwrap_or_else(|| file_stamp(&ts));
        let text = s("text");
        let err = s("error");
        let status = match s("status").as_deref().and_then(EntryStatus::parse) {
            Some(v) => v,
            None if err.is_some() => EntryStatus::Failed, // старий формат
            None if text.as_deref().unwrap_or("").is_empty() => EntryStatus::Empty,
            None => EntryStatus::Pasted,
        };
        let mut e = Entry::new(id, ts, status);
        e.audio_s = o.get("audio_s").and_then(Value::as_f64).unwrap_or(0.0);
        e.audio_file = file;
        e.text = text;
        e.error = err;
        e.retryable = o.get("retryable").and_then(Value::as_bool).unwrap_or(false);
        e.attempts = o.get("attempts").and_then(Value::as_i64).unwrap_or(0);
        e.app_bundle = s("app_bundle").or_else(|| s("front_app"));
        e.app_name = s("app_name").or_else(|| e.app_bundle.as_deref().map(app_display_name));
        e.total_ms = o.get("total_ms").and_then(Value::as_i64);
        e.key_tail = s("key_tail");
        e.transcript_id = s("transcript_id");
        e.engine = s("engine");
        e.cost_usd = o.get("cost_usd").and_then(Value::as_f64);
        e.updated = s("updated").as_deref().and_then(parse_iso).unwrap_or(ts);
        Some(e)
    }
}

/// «C:\…\Telegram.exe» → «Telegram»; «com.apple.Terminal» → «Terminal».
pub fn app_display_name(bundle: &str) -> String {
    let last = bundle.rsplit(['\\', '/']).next().unwrap_or(bundle);
    let stem = last.strip_suffix(".exe").or_else(|| last.strip_suffix(".EXE")).unwrap_or(last);
    stem.rsplit('.').next().unwrap_or(stem).to_string()
}

/// Усі диктовки, нові зверху. `version` росте з кожною зміною (щоб інтерфейс знав, що перемальовувати).
#[derive(Default)]
pub struct HistoryStore {
    pub entries: Vec<Entry>,
    pub version: u64,
    /// Для перевірки вигляду: нічого не пише на диск.
    pub read_only: bool,
    line_count: usize,
}

impl HistoryStore {
    pub fn load(&mut self) {
        let Ok(s) = std::fs::read_to_string(crate::paths::history_path()) else { return };
        let mut order: Vec<String> = Vec::new();
        let mut by_id: std::collections::HashMap<String, Entry> = std::collections::HashMap::new();
        let mut lines = 0;
        for line in s.split('\n').filter(|l| !l.is_empty()) {
            lines += 1;
            let Ok(Value::Object(o)) = serde_json::from_str::<Value>(line) else { continue };
            let Some(e) = Entry::from_json(&o) else { continue };
            if !by_id.contains_key(&e.id) {
                order.push(e.id.clone());
            }
            by_id.insert(e.id.clone(), e);
        }
        self.line_count = lines;
        let mut entries: Vec<Entry> = order.into_iter().filter_map(|id| by_id.remove(&id)).collect();
        entries.sort_by(|a, b| b.ts.cmp(&a.ts));
        self.entries = entries;
        self.version += 1;
        if !self.read_only && self.line_count > self.entries.len() * 2 + 50 {
            self.compact();
        }
    }

    /// Лише для перевірки вигляду: показати готовий набір без файлів.
    pub fn preview(&mut self, mut list: Vec<Entry>) {
        self.read_only = true;
        list.sort_by(|a, b| b.ts.cmp(&a.ts));
        self.entries = list;
        self.version += 1;
    }

    pub fn put(&mut self, mut e: Entry) {
        e.updated = crate::time::now();
        let line = e.to_json();
        if let Some(i) = self.entries.iter().position(|x| x.id == e.id) {
            self.entries[i] = e;
        } else {
            self.entries.insert(0, e);
            self.entries.sort_by(|a, b| b.ts.cmp(&a.ts));
        }
        self.version += 1;
        if self.read_only {
            return;
        }
        crate::paths::ensure_dirs();
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(crate::paths::history_path()) {
            let _ = f.write_all((line + "\n").as_bytes());
        }
        self.line_count += 1;
    }

    pub fn update(&mut self, id: &str, change: impl FnOnce(&mut Entry)) {
        let Some(mut e) = self.entry(id).cloned() else { return };
        change(&mut e);
        self.put(e);
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn last_with_text(&self) -> Option<&Entry> {
        self.entries.iter().find(|e| e.has_text() && e.status != EntryStatus::Discarded)
    }

    /// Переписує файл: по рядку на диктовку.
    fn compact(&mut self) {
        let text: String = self.entries.iter().rev().map(|e| e.to_json() + "\n").collect();
        if crate::paths::write_atomic(&crate::paths::history_path(), text.as_bytes()).is_ok() {
            self.line_count = self.entries.len();
            crate::vlog!("історію ущільнено: {} диктовок", self.entries.len());
        }
    }
}

/// Ключ останньої вдалої диктовки — з history.jsonl, щоб пам'ятати його і після перезапуску.
pub fn last_good_key_tail() -> Option<String> {
    let s = std::fs::read_to_string(crate::paths::history_path()).ok()?;
    for line in s.split('\n').rev() {
        let Ok(Value::Object(o)) = serde_json::from_str::<Value>(line) else { continue };
        if o.get("error").is_some_and(Value::is_null) {
            if let Some(t) = o.get("key_tail").and_then(Value::as_str).filter(|t| !t.is_empty()) {
                return Some(t.to_string());
            }
        }
    }
    None
}
