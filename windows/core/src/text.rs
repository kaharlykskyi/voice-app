//! Дрібні формати для написів: «19,9», «1:23», «1 245», «5 слів», «$49,57», «2 год 13 хв».
//! Усе — перевірені rust-anything порти Support.swift і Usage.swift (звірені з оригіналом).
use crate::ported::support;


/// 19.94 → «19,9»
pub fn ua1(v: f64) -> String {
    support::ua1(v).unwrap_or_default()
}

/// 83.4 → «1:23»
pub fn clock(seconds: f64) -> String {
    support::clock(seconds).unwrap_or_default()
}

/// 1245 → «1 245» (з нерозривним пробілом)
pub fn group_digits(n: i64) -> String {
    support::group_digits(n).unwrap_or_else(|_| n.to_string())
}

/// 1 слово, 2 слова, 5 слів, 11 слів, 21 слово.
pub fn ua_plural<'a>(n: i64, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    match support::ua_plural(n, one.into(), few.into(), many.into()).as_deref() {
        Ok(x) if x == one => one,
        Ok(x) if x == few => few,
        _ => many,
    }
}

pub fn word_count(s: &str) -> usize {
    support::word_count(s.to_string()).unwrap_or(0).max(0) as usize
}

pub fn words_text(n: i64) -> String {
    support::words_text(n).unwrap_or_default()
}

/// Перші n символів одним рядком, з «…», якщо обрізано.
pub fn snippet(s: Option<&str>, n: usize) -> String {
    support::snippet(s.map(String::from), n as i64).unwrap_or_default()
}

/// 49.8 → «$49,80», 50 → «$50», 0.004 → «<$0,01».
pub fn usd(v: f64) -> String {
    crate::ported::usage::usd(v).unwrap_or_default()
}

/// «$49.72 credits remaining», «49,72» → 49.72.
pub fn parse_usd(s: &str) -> Option<f64> {
    crate::ported::usage::parse_usd(s.to_string()).ok().flatten()
}

/// 45 → «45 с», 754 → «12 хв», 7980 → «2 год 13 хв».
pub fn spoken_time(s: f64) -> String {
    crate::ported::usage::spoken_time(s).unwrap_or_default()
}

/// 860 000 → «840 КБ», 124 000 000 → «118 МБ», 1 300 000 000 → «1,2 ГБ» (у двійкових одиницях, як Провідник).
pub fn file_size(bytes: u64) -> String {
    let b = bytes as f64;
    let (kb, mb, gb) = (1024.0, 1024.0 * 1024.0, 1024.0 * 1024.0 * 1024.0);
    if b < mb {
        format!("{}\u{a0}КБ", (b / kb).ceil() as u64)
    } else if b < gb {
        let v = b / mb;
        if v < 10.0 { format!("{}\u{a0}МБ", ua1(v)) } else { format!("{}\u{a0}МБ", v.round() as u64) }
    } else {
        format!("{}\u{a0}ГБ", ua1(b / gb))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats() {
        assert_eq!(words_text(5), "5 слів");
        assert_eq!(words_text(21), "21 слово");
        assert_eq!(group_digits(1245), "1\u{a0}245");
        assert_eq!(usd(49.8), "$49,80");
        assert_eq!(usd(50.0), "$50");
        assert_eq!(usd(0.004), "<$0,01");
        assert_eq!(parse_usd("$49.72 credits remaining"), Some(49.72));
        assert_eq!(parse_usd("49,72"), Some(49.72));
        assert_eq!(spoken_time(7980.0), "2\u{a0}год 13\u{a0}хв");
        assert_eq!(clock(83.4), "1:23");
        assert_eq!(snippet(Some("абвгд"), 3), "абв…");
    }
}
