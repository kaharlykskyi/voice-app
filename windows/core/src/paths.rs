//! Де лежать дані Voice. Ті самі файли й формати, що на Mac:
//! keys.txt, history.jsonl, settings.json, dictionary.txt, state.json, audio/<id>.wav, Voice.log.
//!
//! Windows: %APPDATA%\Voice. Деінде (розробка на Mac) — ~/Library/Application Support/Voice-dev,
//! щоб не чіпати дані справжнього Voice для Mac. VOICE_DATA_DIR перекриває обидва.
use std::path::PathBuf;
use std::sync::OnceLock;

fn base() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        if let Some(d) = std::env::var_os("VOICE_DATA_DIR") {
            return PathBuf::from(d);
        }
        if cfg!(windows) {
            if let Some(a) = std::env::var_os("APPDATA") {
                return PathBuf::from(a).join("Voice");
            }
        }
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default();
        PathBuf::from(home).join("Library/Application Support/Voice-dev")
    })
}

pub fn data_dir() -> PathBuf {
    base().clone()
}
pub fn audio_dir() -> PathBuf {
    base().join("audio")
}
pub fn keys_path() -> PathBuf {
    base().join("keys.txt")
}
pub fn history_path() -> PathBuf {
    base().join("history.jsonl")
}
pub fn settings_path() -> PathBuf {
    base().join("settings.json")
}
pub fn state_path() -> PathBuf {
    base().join("state.json")
}
pub fn vocabulary_path() -> PathBuf {
    base().join("dictionary.txt")
}
pub fn log_path() -> PathBuf {
    base().join("Voice.log")
}

/// Створити теки даних і звуку (якщо їх ще немає).
pub fn ensure_dirs() {
    let _ = std::fs::create_dir_all(audio_dir());
}

/// Записати файл атомарно: спершу поруч, потім перейменувати.
pub fn write_atomic(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

/// Скільки місця займає звук диктовок: (байтів, файлів).
pub fn audio_usage() -> (u64, usize) {
    let Ok(rd) = std::fs::read_dir(audio_dir()) else { return (0, 0) };
    rd.filter_map(|e| e.ok())
        .filter_map(|e| e.metadata().ok().filter(|m| m.is_file()))
        .fold((0, 0), |(b, n), m| (b + m.len(), n + 1))
}
