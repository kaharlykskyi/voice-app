//! Автоочищення звуку диктовок (замість давнішого «старший за 14 днів»): коли записи в audio/ займають більше за
//! ліміт із налаштувань, найстаріші видаляються — із запасом, до 80 % ліміту, щоб не чистити після кожної диктовки.
//! Текст лишається в історії (у диктовки просто зникає audio_file).
//!
//! Порядок: спершу файли, на які не посилається жодна диктовка (найстаріші за часом зміни), далі звук диктовок
//! від найстаріших, а звук нерозпізнаних (їх ще можна розпізнати) — лише коли більше нічого не лишилось.
//! Диктовку, що саме записується чи розпізнається, не чіпаємо.
use crate::history::{EntryStatus, HistoryStore};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Мегабайт (двійковий, як Провідник): так рахуються і ліміт, і написи розміру.
pub const MB: u64 = 1024 * 1024;
/// До якої частки ліміту чистити, коли його перевищено.
pub const KEEP_SHARE: f64 = 0.8;

/// Файл у теці звуку.
#[derive(Clone, Debug)]
pub struct AudioFile {
    pub path: PathBuf,
    pub bytes: u64,
    pub modified: SystemTime,
}

impl AudioFile {
    fn name(&self) -> String {
        file_name(&self.path.display().to_string())
    }
}

/// Що зробило автоочищення.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cleaned {
    /// скільки файлів видалено
    pub files: usize,
    /// скільки байтів звільнено
    pub bytes: u64,
    /// скільки звуку лишилось, байтів
    pub left: u64,
}

/// «…\audio\20261207-193727.wav» → «20261207-193727.wav» (і для шляхів Windows, і для Mac).
fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_string()
}

/// Файли теки звуку (без підтек).
pub fn list_audio(dir: &Path) -> Vec<AudioFile> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.filter_map(|e| e.ok())
        .filter_map(|e| {
            let m = e.metadata().ok().filter(|m| m.is_file())?;
            Some(AudioFile { path: e.path(), bytes: m.len(), modified: m.modified().unwrap_or(SystemTime::UNIX_EPOCH) })
        })
        .collect()
}

/// Ліміт у байтах; None — без обмежень.
pub fn limit_bytes(limit_mb: u32) -> Option<u64> {
    (limit_mb > 0).then_some(limit_mb as u64 * MB)
}

/// Кандидати на видалення — індекси у `files`, у тому порядку, в якому їх видаляти:
/// нічиї файли (найстаріші спершу), звук диктовок (найстаріші спершу), звук нерозпізнаних (найстаріші спершу).
/// `busy` — id диктовок, яких не чіпати (запис, розпізнавання, повтор).
pub fn candidates(files: &[AudioFile], store: &HistoryStore, busy: &HashSet<String>) -> Vec<usize> {
    // ім'я файлу → (найстаріша мітка диктовки, чи хтось зайнятий, чи є нерозпізнана)
    let mut owners: HashMap<String, (crate::time::Stamp, bool, bool)> = HashMap::new();
    for e in &store.entries {
        let Some(f) = e.audio_file.as_deref() else { continue };
        let o = owners.entry(file_name(f)).or_insert((e.ts, false, false));
        o.0 = o.0.min(e.ts);
        o.1 |= e.busy() || busy.contains(&e.id);
        o.2 |= e.status == EntryStatus::Failed;
    }
    let mut orphans: Vec<usize> = Vec::new();
    let mut done: Vec<(crate::time::Stamp, usize)> = Vec::new();
    let mut failed: Vec<(crate::time::Stamp, usize)> = Vec::new();
    for (i, f) in files.iter().enumerate() {
        match owners.get(&f.name()) {
            None => orphans.push(i),
            Some((_, true, _)) => {}
            Some((ts, false, true)) => failed.push((*ts, i)),
            Some((ts, false, false)) => done.push((*ts, i)),
        }
    }
    orphans.sort_by_key(|&i| (files[i].modified, files[i].path.clone()));
    done.sort();
    failed.sort();
    orphans.into_iter().chain(done.into_iter().map(|x| x.1)).chain(failed.into_iter().map(|x| x.1)).collect()
}

/// Що видалити, щоб звуку лишилось не більше за 80 % ліміту (якщо ліміт перевищено). Порожньо — нічого.
pub fn plan(files: &[AudioFile], store: &HistoryStore, busy: &HashSet<String>, limit_mb: u32) -> Vec<usize> {
    let Some(limit) = limit_bytes(limit_mb) else { return Vec::new() };
    let mut total: u64 = files.iter().map(|f| f.bytes).sum();
    if total <= limit {
        return Vec::new();
    }
    let target = (limit as f64 * KEEP_SHARE) as u64;
    let mut out = Vec::new();
    for i in candidates(files, store, busy) {
        if total <= target {
            break;
        }
        total -= files[i].bytes;
        out.push(i);
    }
    out
}

/// Автоочищення теки `dir`: видаляє, поки звуку більше за 80 % ліміту (файл, що не видаляється, — пропускає),
/// і прибирає audio_file у диктовок, чий звук видалено. None — ліміт не перевищено (або без обмежень).
pub fn auto_cleanup_in(dir: &Path, store: &mut HistoryStore, limit_mb: u32, busy: &HashSet<String>) -> Option<Cleaned> {
    let limit = limit_bytes(limit_mb)?;
    let files = list_audio(dir);
    let mut total: u64 = files.iter().map(|f| f.bytes).sum();
    if total <= limit {
        return None;
    }
    let target = (limit as f64 * KEEP_SHARE) as u64;
    let mut gone: HashSet<String> = HashSet::new();
    let (mut n, mut freed) = (0usize, 0u64);
    for i in candidates(&files, store, busy) {
        if total <= target {
            break;
        }
        let f = &files[i];
        if std::fs::remove_file(&f.path).is_ok() {
            total -= f.bytes;
            freed += f.bytes;
            n += 1;
            gone.insert(f.name());
        }
    }
    let ids: Vec<String> = store
        .entries
        .iter()
        .filter(|e| e.audio_file.as_deref().is_some_and(|f| gone.contains(&file_name(f))))
        .map(|e| e.id.clone())
        .collect();
    for id in ids {
        store.update(&id, |e| e.audio_file = None);
    }
    Some(Cleaned { files: n, bytes: freed, left: total })
}

/// Автоочищення теки звуку Voice.
pub fn auto_cleanup(store: &mut HistoryStore, limit_mb: u32, busy: &HashSet<String>) -> Option<Cleaned> {
    auto_cleanup_in(&crate::paths::audio_dir(), store, limit_mb, busy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Entry;
    use std::time::Duration;

    fn file(dir: &Path, name: &str, mb: u64, age_s: u64) -> AudioFile {
        let path = dir.join(name);
        let f = std::fs::File::create(&path).unwrap();
        f.set_len(mb * MB).unwrap();
        let modified = SystemTime::now() - Duration::from_secs(age_s);
        f.set_modified(modified).unwrap();
        AudioFile { path, bytes: mb * MB, modified }
    }

    fn entry(dir: &Path, id: &str, minutes_ago: i64, status: EntryStatus) -> Entry {
        let mut e = Entry::new(id.into(), crate::time::now() - chrono::Duration::minutes(minutes_ago), status);
        e.audio_file = Some(dir.join(format!("{id}.wav")).display().to_string());
        e
    }

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("voice-cleanup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// 10 файлів по 40 МБ = 400 МБ при ліміті 300: чистимо до 240 МБ — тобто 4 файли.
    /// Спершу нічий файл, далі найстаріші розпізнані, нерозпізнаний — останнім; зайнятий не чіпаємо.
    #[test]
    fn order_and_hysteresis() {
        let dir = temp_dir("order");
        let mut files = vec![file(&dir, "orphan.wav", 40, 10)];
        let mut list = vec![];
        for i in 0..9 {
            let id = format!("e{i}");
            files.push(file(&dir, &format!("{id}.wav"), 40, 100));
            // e8 — найстаріший, але нерозпізнаний; e7 — другий найстаріший, але саме розпізнається
            let status = match i {
                8 => EntryStatus::Failed,
                7 => EntryStatus::Transcribing,
                _ => EntryStatus::Pasted,
            };
            list.push(entry(&dir, &id, 100 + i as i64 * 10, status));
        }
        let mut store = HistoryStore::default();
        store.preview(list);
        let busy = HashSet::new();
        let names = |v: Vec<usize>| v.iter().map(|&i| files[i].name()).collect::<Vec<_>>();
        assert_eq!(names(plan(&files, &store, &busy, 300)), ["orphan.wav", "e6.wav", "e5.wav", "e4.wav"]);
        let all = names(candidates(&files, &store, &busy));
        assert_eq!(all.last().map(String::as_str), Some("e8.wav"));
        assert!(!all.contains(&"e7.wav".to_string()));
        // повтор, що йде, — теж зайнятий
        let busy: HashSet<String> = ["e6".to_string()].into();
        assert_eq!(names(plan(&files, &store, &busy, 300)), ["orphan.wav", "e5.wav", "e4.wav", "e3.wav"]);
        // без обмежень і під лімітом — нічого
        assert!(plan(&files, &store, &busy, 0).is_empty());
        assert!(plan(&files, &store, &busy, 400).is_empty());

        let done = auto_cleanup_in(&dir, &mut store, 300, &HashSet::new()).unwrap();
        assert_eq!(done, Cleaned { files: 4, bytes: 160 * MB, left: 240 * MB });
        assert!(!dir.join("orphan.wav").exists() && !dir.join("e6.wav").exists() && dir.join("e3.wav").exists());
        assert_eq!(store.entry("e6").unwrap().audio_file, None);
        assert!(store.entry("e3").unwrap().audio_file.is_some());
        // уже в межах — нічого не робить
        assert_eq!(auto_cleanup_in(&dir, &mut store, 300, &HashSet::new()), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Нерозпізнані видаляються лише тоді, коли інших кандидатів не лишилось.
    #[test]
    fn failed_last() {
        let dir = temp_dir("failed");
        let files = vec![file(&dir, "a.wav", 200, 50), file(&dir, "b.wav", 200, 50)];
        let mut store = HistoryStore::default();
        store.preview(vec![entry(&dir, "a", 500, EntryStatus::Failed), entry(&dir, "b", 5, EntryStatus::Copied)]);
        let order = |mb| plan(&files, &store, &HashSet::new(), mb).iter().map(|&i| files[i].name()).collect::<Vec<_>>();
        assert_eq!(order(300), ["b.wav"]);
        assert_eq!(order(150), ["b.wav", "a.wav"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
