//! Ключі AssemblyAI — keys.txt, по одному в рядку; якщо ключ не приймається, Voice бере наступний.
//! У журналах і на екрані — лише останні 6 символів.

pub fn load_keys() -> Vec<String> {
    let Ok(s) = std::fs::read_to_string(crate::paths::keys_path()) else { return Vec::new() };
    s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

pub fn key_tail(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    chars[chars.len().saturating_sub(6)..].iter().collect()
}

/// Схоже на ключ AssemblyAI: 32 шістнадцяткові символи (щоб підставити з буфера, якщо він там).
pub fn looks_like_key(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// З якого ключа почати: з того, що спрацював востаннє.
pub fn start_index(keys: &[String], last_good: Option<&str>) -> usize {
    let Some(t) = last_good else { return 0 };
    keys.iter().position(|k| key_tail(k) == t).unwrap_or(0)
}

/// Новий ключ — першим у keys.txt (решта лишаються запасними, без повторів).
pub fn save_key_first(key: &str) {
    let rest: Vec<String> = load_keys().into_iter().filter(|k| k != key).collect();
    let mut text = String::from(key);
    for k in rest {
        text.push('\n');
        text.push_str(&k);
    }
    text.push('\n');
    crate::paths::ensure_dirs();
    let _ = crate::paths::write_atomic(&crate::paths::keys_path(), text.as_bytes());
}
