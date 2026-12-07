//! The Rust port of `Dictation.swift`'s pure parts: how long to wait for a whole file, and tidying
//! the recognized text (drop «э-э» fillers, start every sentence with a capital letter).
//!
//! Swift semantics kept on purpose: words are split on clusters whose first scalar is whitespace;
//! `Character.isLetter` is the first scalar's `Alphabetic` property; `lowercased()`/`uppercased()` map
//! each scalar on its own (no final-sigma rule); characters compare as whole clusters.

#![forbid(unsafe_code)]

use std::sync::LazyLock;

use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

/// «Э-э», «эм», «мм», «а-а» after lowercasing and keeping only letters and «-».
static FILLER: LazyLock<Regex> = LazyLock::new(|| {
    // INFALLIBLE: a fixed pattern that compiles
    Regex::new("^(э+(-э+)*|е(-е+)+|эм+|м{2,}|а(-а+)+)$").expect("filler pattern")
});

/// Port of `dictationDeadline` (`Dictation.swift:25`): how long to wait for a whole file.
pub fn dictation_deadline(audio_s: f64) -> Result<f64, String> {
    Ok(8.0 + audio_s / 10.0)
}

/// `Character.isLetter`.
fn is_letter(g: &str) -> bool {
    g.chars().next().is_some_and(char::is_alphabetic)
}

/// Swift `split(whereSeparator: { $0.isWhitespace })`.
fn swift_words(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, g) in s.grapheme_indices(true) {
        if g.chars().next().is_some_and(char::is_whitespace) {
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

/// «Э-э», «эм», «мм», «а-а» — fillers.
fn is_filler(w: &str) -> bool {
    let lower: String = w.chars().flat_map(char::to_lowercase).collect();
    let n: String = lower
        .graphemes(true)
        .filter(|g| is_letter(g) || *g == "-")
        .collect();
    !n.is_empty() && FILLER.is_match(&n)
}

fn ends_sentence(w: &str) -> bool {
    let closing = ["»", "\"", "'", ")", "]"];
    match w.graphemes(true).rev().find(|g| !closing.contains(g)) {
        Some(c) => [".", "!", "?", "…"].contains(&c),
        None => false,
    }
}

/// The first letter in upper case.
fn capitalized(w: &str) -> String {
    match w.grapheme_indices(true).find(|(_, g)| is_letter(g)) {
        Some((i, g)) => {
            let upper: String = g.chars().flat_map(char::to_uppercase).collect();
            format!("{}{upper}{}", &w[..i], &w[i + g.len()..])
        }
        None => w.to_string(),
    }
}

/// Port of `tidyText` (`Dictation.swift:262`): drops «э-э» and starts every sentence with a capital.
pub fn tidy_text(s: String) -> Result<String, String> {
    let mut out: Vec<String> = Vec::new();
    let mut start = true;
    for w in swift_words(&s) {
        if is_filler(w) {
            // «…язык э-э.» — the filler's full stop goes to the word before it
            let open = out
                .last_mut()
                .filter(|l| ends_sentence(w) && !ends_sentence(l));
            if let Some(last) = open {
                *last = format!("{}.", last.trim_matches([',', ';', ':']));
                start = true;
            }
            continue;
        }
        out.push(if start { capitalized(w) } else { w.to_string() });
        start = ends_sentence(w);
    }
    Ok(out.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadline() {
        assert_eq!(dictation_deadline(60.0).unwrap(), 14.0);
    }

    #[test]
    fn tidy() {
        assert_eq!(tidy_text("ну э-э давай".into()).unwrap(), "Ну давай");
        assert_eq!(
            tidy_text("это язык, э-э. потом".into()).unwrap(),
            "Это язык. Потом"
        );
        assert_eq!(
            tidy_text("мм. да! «так» нет".into()).unwrap(),
            "Да! «Так» нет"
        );
        assert_eq!(
            tidy_text("он сказал: «да.» и ушёл".into()).unwrap(),
            "Он сказал: «да.» И ушёл"
        );
        assert_eq!(tidy_text("  ".into()).unwrap(), "");
        assert!(is_filler("Эм,"));
        assert!(!is_filler("эмм-м"));
        assert_eq!(capitalized("«ßa"), "«SSa");
    }
}
