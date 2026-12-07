//! The Rust port of `Support.swift`: small formats (Ukrainian numbers and plurals), word counts,
//! JSON pieces with a fixed field order, and AssemblyAI key helpers.
//!
//! Swift semantics kept on purpose: `String.count`, `prefix` and `suffix` count grapheme clusters;
//! `==` on strings is canonical equivalence (compared here in NFC); `Character.isWhitespace` looks at
//! the first scalar of a cluster; `Int(Double)` and `prefix` with a negative length trap (here: panic);
//! `String(format:)` behaves like C `printf` (`%d` takes 32 bits).

#![forbid(unsafe_code)]

use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

const NBSP: char = '\u{00A0}';

// MARK: - Swift helpers

/// Swift `max(x, y)`: `y >= x ? y : x` (NaN in `x` survives, unlike `f64::max`).
fn swift_max(x: f64, y: f64) -> f64 {
    if y >= x { y } else { x }
}

/// Swift `min(x, y)`: `y < x ? y : x`.
fn swift_min(x: f64, y: f64) -> f64 {
    if y < x { y } else { x }
}

/// Swift `Int(x)` for a `Double`: truncates, traps on NaN, infinity and values out of range.
fn swift_int(x: f64) -> i64 {
    let limit = -(i64::MIN as f64);
    if !(-limit..limit).contains(&x) {
        // INFALLIBLE: Swift traps on this conversion; the bridge turns this panic into the same trap
        panic!("Fatal error: Double value cannot be converted to Int");
    }
    x as i64
}

/// `Character.isWhitespace`: the first scalar has the Unicode `White_Space` property.
fn is_whitespace_cluster(g: &str) -> bool {
    g.chars().next().is_some_and(char::is_whitespace)
}

/// `CharacterSet.whitespaces`: general category Zs and tab.
fn is_cs_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// `CharacterSet.whitespacesAndNewlines`: Z*, U+0009…U+000D and U+0085.
fn is_cs_whitespace_or_newline(c: char) -> bool {
    is_cs_whitespace(c)
        || matches!(
            c,
            '\n' | '\u{0B}' | '\u{0C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}'
        )
}

/// Grapheme `Extend` (not `SpacingMark`, not ZWJ): an emoji, `c`, ZWJ and an emoji stay one cluster only then.
fn is_grapheme_extend(c: char) -> bool {
    format!("\u{1F600}{c}\u{200D}\u{1F600}")
        .graphemes(true)
        .count()
        == 1
}

/// `s.replacingOccurrences(of: "\n", with: " ")` (Foundation): a newline followed by a combining
/// (`Extend`) character is part of a composed sequence and is not matched.
fn replace_newlines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\n' && !it.peek().is_some_and(|&n| is_grapheme_extend(n)) {
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

/// Swift `split(whereSeparator: { $0.isWhitespace })`: non-empty runs of clusters.
fn swift_words(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, g) in s.grapheme_indices(true) {
        if is_whitespace_cluster(g) {
            if let Some(b) = start.take() {
                out.push(&s[b..i]);
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(b) = start {
        out.push(&s[b..]);
    }
    out
}

/// C `printf("%.{prec}f", v)`: exact digits, ties to even, `nan`, `inf`.
fn printf_f(v: f64, prec: usize) -> String {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    // a Double has at most 1074 fraction digits: past that, only zeros
    let exact = prec.min(1100);
    let mut s = format!("{v:.exact$}");
    s.extend(std::iter::repeat_n('0', prec - exact));
    s
}

// MARK: - Small formats

/// Port of `ua1` (`Support.swift:38`): 19.94 → «19,9».
pub fn ua1(v: f64) -> Result<String, String> {
    Ok(printf_f(v, 1).replace('.', ","))
}

/// Port of `clock` (`Support.swift:41`): 83.4 → «1:23».
pub fn clock(seconds: f64) -> Result<String, String> {
    let s = swift_int(seconds).max(0);
    // `%d` takes the low 32 bits of the Int
    Ok(format!("{}:{:02}", (s / 60) as i32, (s % 60) as i32))
}

/// Port of `groupDigits` (`Support.swift:47`): 1245 → «1 245» (non-breaking space).
pub fn group_digits(n: i64) -> Result<String, String> {
    let s = n.to_string();
    let count = s.chars().count();
    let mut out = String::with_capacity(s.len() + count);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (count - i).is_multiple_of(3) {
            out.push(NBSP);
        }
        out.push(ch);
    }
    Ok(out)
}

/// Port of `uaPlural` (`Support.swift:58`): 1 слово, 2 слова, 5 слів, 11 слів, 21 слово.
pub fn ua_plural(n: i64, one: String, few: String, many: String) -> Result<String, String> {
    let (m10, m100) = (n % 10, n % 100);
    if m10 == 1 && m100 != 11 {
        return Ok(one);
    }
    if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
        return Ok(few);
    }
    Ok(many)
}

/// Port of `wordCount` (`Support.swift:65`).
pub fn word_count(s: String) -> Result<i64, String> {
    Ok(swift_words(&s).len() as i64)
}

/// Port of `wordsText` (`Support.swift:66`).
pub fn words_text(n: i64) -> Result<String, String> {
    let plural = ua_plural(n, "слово".into(), "слова".into(), "слів".into())?;
    Ok(format!("{} {plural}", group_digits(n)?))
}

/// Port of `snippet` (`Support.swift:69`): the first n characters on one line, with «…» if cut.
pub fn snippet(s: Option<String>, n: i64) -> Result<String, String> {
    let s = s.unwrap_or_default();
    let t = replace_newlines(s.trim_matches(is_cs_whitespace_or_newline));
    let count = t.graphemes(true).count();
    if (count as i64) <= n {
        return Ok(t);
    }
    if n < 0 {
        // INFALLIBLE: Swift's `prefix` traps on a negative length; this panic is the same trap
        panic!("Fatal error: Can't take a prefix of negative length from a collection");
    }
    let head: String = t.graphemes(true).take(n as usize).collect();
    Ok(format!("{}…", head.trim_matches(is_cs_whitespace)))
}

// MARK: - JSON with a fixed field order

/// Port of `jstr` (`Support.swift:97`): a JSON string as `JSONSerialization` writes it, `/` unescaped.
pub fn jstr(s: Option<String>) -> Result<String, String> {
    let Some(s) = s else { return Ok("null".into()) };
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{0C}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    Ok(out)
}

/// Port of `jint` (`Support.swift:103`).
pub fn jint(v: Option<i64>) -> Result<String, String> {
    Ok(v.map_or_else(|| "null".into(), |v| v.to_string()))
}

/// Port of `jnum` (`Support.swift:104`): `String(format: "%.<digits>f", v)`.
/// Negative digits read as `%.-Nf`, which `printf` takes as precision 0, left-justified in width N.
pub fn jnum(v: Option<f64>, digits: i64) -> Result<String, String> {
    let Some(v) = v else { return Ok("null".into()) };
    if digits >= i64::from(i32::MAX) || digits <= i64::from(i32::MIN) {
        // INFALLIBLE: Foundation's `String(format:)` crashes (SIGSEGV) here; this panic is that trap
        panic!("String(format:) crashes on a precision or width beyond Int32");
    }
    if digits >= 0 {
        let int_len = printf_f(v, 0).len() as i64;
        if int_len + 1 + digits > i64::from(i32::MAX) {
            // INFALLIBLE: Foundation's `String(format:)` overflows and crashes here; this panic is that trap
            panic!("String(format:) overflow");
        }
        return Ok(printf_f(v, digits as usize));
    }
    let width = (-digits) as usize;
    Ok(format!("{:<width$}", printf_f(v, 0)))
}

/// Port of `jbool` (`Support.swift:105`).
pub fn jbool(v: bool) -> Result<String, String> {
    Ok(if v { "true" } else { "false" }.into())
}

// MARK: - Keys (only the last 6 characters in logs)

/// Port of `keyTail` (`Support.swift:131`): the last 6 characters.
pub fn key_tail(key: String) -> Result<String, String> {
    let g: Vec<&str> = key.graphemes(true).collect();
    Ok(g[g.len().saturating_sub(6)..].concat())
}

/// Port of `looksLikeKey` (`Support.swift:143`): `^[0-9a-fA-F]{32}$` — in `String.range(of:options:
/// .regularExpression)` `$` matches only at the very end (not before a final newline).
pub fn looks_like_key(s: String) -> Result<bool, String> {
    Ok(s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Port of `startIndex` (`Support.swift:157`): where the key of the last good dictation is.
pub fn start_index(keys: Vec<String>, last_good: Option<String>) -> Result<i64, String> {
    let Some(t) = last_good else { return Ok(0) };
    let t: String = t.nfc().collect();
    for (i, k) in keys.into_iter().enumerate() {
        if key_tail(k)?.nfc().eq(t.chars()) {
            return Ok(i as i64);
        }
    }
    Ok(0)
}

// MARK: - Level

/// Port of `levelFromRMS` (`Support.swift:220`): RMS → 0…1 for the bar, −52 dB → 0, −12 dB → 1.
pub fn level_from_rms(rms: f64) -> Result<f64, String> {
    let rms = rms as f32;
    let db = 20.0 * swift_max(f64::from(rms), 1e-6).log10();
    Ok(f64::from(
        swift_min(1.0, swift_max(0.0, (db + 52.0) / 40.0)) as f32,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(ua1(19.94).unwrap(), "19,9");
        assert_eq!(clock(83.4).unwrap(), "1:23");
        assert_eq!(clock(9_007_199_254_740_992.0).unwrap(), "-2004318072:32");
        assert_eq!(group_digits(1245).unwrap(), "1\u{A0}245");
        assert_eq!(group_digits(-245).unwrap(), "-\u{A0}245");
        assert_eq!(words_text(21).unwrap(), "21 слово");
        assert_eq!(words_text(12).unwrap(), "12 слів");
        assert_eq!(words_text(3).unwrap(), "3 слова");
    }

    #[test]
    fn words_and_snippets() {
        assert_eq!(word_count(" \u{301}a b\r\nc ".into()).unwrap(), 3);
        assert_eq!(
            snippet(Some("  привіт\nсвіт  ".into()), 20).unwrap(),
            "привіт світ"
        );
        assert_eq!(snippet(Some("один два три".into()), 5).unwrap(), "один…");
        assert_eq!(snippet(Some("a\r\nb".into()), 9).unwrap(), "a\r b");
        assert_eq!(
            snippet(Some("a\n\u{301}b".into()), 9).unwrap(),
            "a\n\u{301}b"
        );
        assert_eq!(snippet(None, 3).unwrap(), "");
    }

    #[test]
    fn json() {
        assert_eq!(
            jstr(Some("a\"/\\\u{1}\u{7f}".into())).unwrap(),
            "\"a\\\"/\\\\\\u0001\u{7f}\""
        );
        assert_eq!(jstr(None).unwrap(), "null");
        assert_eq!(jnum(Some(2.5), 0).unwrap(), "2");
        assert_eq!(jnum(Some(-1.5), -4).unwrap(), "-2  ");
        assert_eq!(jnum(Some(1.0), 1200).unwrap().len(), 1202);
        assert_eq!(jnum(Some(f64::NAN), 2).unwrap(), "nan");
    }

    #[test]
    fn keys() {
        let k = "0123456789abcdef0123456789ABCDEF";
        assert!(looks_like_key(k.into()).unwrap());
        assert!(!looks_like_key(format!("{k}\n")).unwrap());
        assert!(!looks_like_key(format!("{k}\n\n")).unwrap());
        assert_eq!(key_tail("abcdefgh".into()).unwrap(), "cdefgh");
        assert_eq!(
            start_index(
                vec!["xx123456".into(), "yyabcdef".into()],
                Some("abcdef".into())
            )
            .unwrap(),
            1
        );
        assert_eq!(start_index(vec!["x".into()], Some("q".into())).unwrap(), 0);
    }

    #[test]
    fn level() {
        assert_eq!(level_from_rms(0.1).unwrap(), f64::from(0.8f32));
        assert_eq!(level_from_rms(f64::NAN).unwrap(), 0.0);
    }
}
