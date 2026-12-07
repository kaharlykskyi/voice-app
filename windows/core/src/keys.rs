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
    let mut keys = vec![key.to_string()];
    keys.extend(load_keys().into_iter().filter(|k| k != key));
    save_keys(&keys);
}

/// Записати ключі в keys.txt, по одному в рядку, у цьому порядку.
pub fn save_keys(keys: &[String]) {
    let text: String = keys.iter().map(|k| format!("{k}\n")).collect();
    crate::paths::ensure_dirs();
    let _ = crate::paths::write_atomic(&crate::paths::keys_path(), text.as_bytes());
}

/// Ключ `key` замість того, що на місці `i` (там само в списку); такий самий деінде — прибрати.
/// `i` за межами — додати в кінець.
pub fn replace_at(keys: &[String], i: usize, key: &str) -> Vec<String> {
    if i >= keys.len() {
        return append(keys, key);
    }
    keys.iter()
        .enumerate()
        .filter_map(|(j, k)| if j == i { Some(key.to_string()) } else { (k != key).then(|| k.clone()) })
        .collect()
}

/// Без ключа на місці `i` (за межами — як було).
pub fn remove_at(keys: &[String], i: usize) -> Vec<String> {
    keys.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, k)| k.clone()).collect()
}

/// Ключ у кінець (запасним), якщо такого ще немає.
pub fn append(keys: &[String], key: &str) -> Vec<String> {
    let mut out = keys.to_vec();
    if !out.iter().any(|k| k == key) {
        out.push(key.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn edit_list() {
        let keys = v(&["a", "b", "c"]);
        assert_eq!(replace_at(&keys, 1, "x"), v(&["a", "x", "c"]));
        assert_eq!(replace_at(&keys, 0, "x"), v(&["x", "b", "c"]));
        // той самий ключ — нічого не міняється; ключ, що вже є деінде, — без повтору
        assert_eq!(replace_at(&keys, 1, "b"), keys);
        assert_eq!(replace_at(&keys, 0, "c"), v(&["c", "b"]));
        assert_eq!(replace_at(&keys, 9, "x"), v(&["a", "b", "c", "x"]));
        assert_eq!(remove_at(&keys, 0), v(&["b", "c"]));
        assert_eq!(remove_at(&keys, 2), v(&["a", "b"]));
        assert_eq!(remove_at(&keys, 9), keys);
        assert_eq!(append(&keys, "d"), v(&["a", "b", "c", "d"]));
        assert_eq!(append(&keys, "b"), keys);
        assert_eq!(append(&[], "a"), v(&["a"]));
    }

    #[test]
    fn tails() {
        assert_eq!(key_tail("0123456789abcdef0123456789564e30"), "564e30");
        assert_eq!(key_tail("abc"), "abc");
        assert!(looks_like_key("0123456789abcdef0123456789ABCDEF"));
        assert!(!looks_like_key("0123456789abcdef0123456789abcde"));
        assert_eq!(start_index(&v(&["aa00001", "bb00002"]), Some("b00002")), 1);
    }
}
