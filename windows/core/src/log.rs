//! Журнал: лише зміни стану й помилки; ні ключів, ні тексту диктовок. Як на Mac: до 1 МБ, далі з нуля.
use std::io::Write;
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());

pub fn log(s: &str) {
    let _g = LOCK.lock();
    let path = crate::paths::log_path();
    if std::fs::metadata(&path).map(|m| m.len() > 1_000_000).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    let line = format!("{} {}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), s);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }
    if std::env::var_os("VOICE_LOG_STDERR").is_some() {
        eprint!("{line}");
    }
}

/// `vlog!("…{x}…")` — те саме, що log(&format!(…)).
#[macro_export]
macro_rules! vlog {
    ($($t:tt)*) => { $crate::log::log(&format!($($t)*)) };
}
