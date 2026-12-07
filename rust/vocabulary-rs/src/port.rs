//! The Rust port of `Vocabulary.swift`: the user's dictionary — terms the recognizer must spell
//! exactly so, and replacements for what it still hears its own way («этапи» → «API»).
//!
//! `apply` reproduces the original's `NSRegularExpression` (ICU) search for
//! `(?<![\p{L}\p{N}])<heard>(?![\p{L}\p{N}])` with `.caseInsensitive`: the heard text is a literal
//! that ICU full-case-folds («ß» matches «SS»), the input is folded code point by code point, and
//! a match may not end inside one input character's expansion. Swift semantics kept on purpose:
//! lines split on clusters whose first scalar is a newline, `==` is canonical equivalence (NFC
//! here), `count` counts clusters, `isUppercase`/`isLowercase` follow Swift's `Character` rules.

#![forbid(unsafe_code)]

use caseless::Caseless;
use unicode_normalization::UnicodeNormalization;
use unicode_properties::{GeneralCategory, GeneralCategoryGroup, UnicodeGeneralCategory};
use unicode_segmentation::UnicodeSegmentation;

/// The dictionary: terms for the recognizer and whole-word replacements.
#[derive(Default)]
pub struct Vocabulary {
    /// AssemblyAI hint (keyterms_prompt): up to 100 terms, each up to 50 characters.
    pub terms: Vec<String>,
    fixes: Vec<(Vec<char>, String)>,
}

/// `CharacterSet.whitespaces`: general category Zs and tab.
fn is_cs_whitespace(c: char) -> bool {
    c == '\t' || c.general_category() == GeneralCategory::SpaceSeparator
}

/// Swift `split(separator:maxSplits:)` over clusters, empty pieces dropped (they do not count).
fn swift_split(s: &str, is_sep: impl Fn(&str) -> bool, max_splits: usize) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, g) in s.grapheme_indices(true) {
        if i < start || !is_sep(g) {
            continue;
        }
        if i > start {
            out.push(&s[start..i]);
        }
        start = i + g.len();
        if out.len() == max_splits {
            break;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

fn nfc_eq(a: &str, b: &str) -> bool {
    a.nfc().eq(b.nfc())
}

/// `[\p{L}\p{N}]` under ICU's case-insensitive closure (which adds U+0345, folding to «ι»).
fn is_word_char(c: char) -> bool {
    matches!(
        c.general_category_group(),
        GeneralCategoryGroup::Letter | GeneralCategoryGroup::Number
    ) || c == '\u{345}'
}

fn fold(c: char) -> impl Iterator<Item = char> {
    std::iter::once(c).default_case_fold()
}

impl Vocabulary {
    /// A line «Shell» is a term. A line «шел, шела = Shell» is a replacement (and «Shell» a term too).
    /// «#» starts a comment.
    pub fn parse(s: &str) -> Vocabulary {
        let mut v = Vocabulary::default();
        let newline = |g: &str| {
            g.starts_with([
                '\n', '\u{0B}', '\u{0C}', '\r', '\u{85}', '\u{2028}', '\u{2029}',
            ])
        };
        for raw in swift_split(s, newline, usize::MAX) {
            let line = raw.trim_matches(is_cs_whitespace);
            if line.is_empty() || line.graphemes(true).next() == Some("#") {
                continue;
            }
            let parts: Vec<&str> = swift_split(line, |g| g == "=", 1)
                .into_iter()
                .map(|p| p.trim_matches(is_cs_whitespace))
                .collect();
            // a line of «=» only has no parts: skip it (the original used to crash here)
            let Some(&term) = parts.last() else {
                continue;
            };
            if term.is_empty() {
                continue;
            }
            if !v.terms.iter().any(|t| nfc_eq(t, term)) {
                v.terms.push(term.to_string());
            }
            if parts.len() != 2 {
                continue;
            }
            for heard in swift_split(parts[0], |g| g == ",", usize::MAX) {
                let heard = heard.trim_matches(is_cs_whitespace);
                if !heard.is_empty() {
                    v.fixes.push((
                        heard.chars().default_case_fold().collect(),
                        term.to_string(),
                    ));
                }
            }
        }
        v.terms.retain(|t| t.graphemes(true).count() <= 50);
        v.terms.truncate(100);
        v
    }

    /// Whole-word replacements, case-insensitive. A word starting with a capital (a sentence start)
    /// gets the term with a capital too.
    pub fn apply(&self, s: &str) -> String {
        let mut t = s.to_string();
        for (folded, term) in &self.fixes {
            let mut out = t.clone();
            for (a, b) in find_all(&t, folded).into_iter().rev() {
                // from the end: the ranges in front do not move
                let capital = out[a..b].graphemes(true).next().is_some_and(is_uppercase);
                let term = match term
                    .graphemes(true)
                    .next()
                    .filter(|c| capital && is_lowercase(c))
                {
                    Some(c) => format!("{}{}", upper(c), &term[c.len()..]),
                    None => term.clone(),
                };
                out.replace_range(a..b, &term);
            }
            t = out;
        }
        t
    }
}

/// Byte ranges of every non-overlapping match of the folded literal, left to right.
fn find_all(t: &str, folded: &[char]) -> Vec<(usize, usize)> {
    let before_ok = |s: usize| !t[..s].chars().next_back().is_some_and(is_word_char);
    let after_ok = |e: usize| !t[e..].chars().next().is_some_and(is_word_char);
    let mut out = Vec::new();
    let mut s = 0;
    while let Some(c) = t[s..].chars().next() {
        let hit = Some(s)
            .filter(|&s| before_ok(s))
            .and_then(|s| match_at(t, s, folded))
            .filter(|&e| after_ok(e));
        match hit {
            Some(e) => {
                out.push((s, e));
                s = e;
            }
            None => s += c.len_utf8(),
        }
    }
    out
}

/// Where the folded literal ends when it starts at `s`, or `None`.
fn match_at(t: &str, s: usize, folded: &[char]) -> Option<usize> {
    let mut k = 0;
    for (i, c) in t[s..].char_indices() {
        for f in fold(c) {
            if k == folded.len() || folded[k] != f {
                // past the end inside an expansion, or a different character
                return None;
            }
            k += 1;
        }
        if k == folded.len() {
            return Some(s + i + c.len_utf8());
        }
    }
    None
}

fn upper(s: &str) -> String {
    s.chars().flat_map(char::to_uppercase).collect()
}

fn lower(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).collect()
}

fn single(g: &str) -> Option<char> {
    let mut it = g.chars();
    it.next().filter(|_| it.next().is_none())
}

/// Swift `Character.isCased`.
fn is_cased(g: &str) -> bool {
    let cased = |c: char| {
        c.is_lowercase()
            || c.is_uppercase()
            || c.general_category() == GeneralCategory::TitlecaseLetter
    };
    single(g).is_some_and(cased) || !nfc_eq(g, &upper(g)) || !nfc_eq(g, &lower(g))
}

/// Swift `Character.isUppercase`.
fn is_uppercase(g: &str) -> bool {
    single(g).is_some_and(char::is_uppercase) || (nfc_eq(g, &upper(g)) && is_cased(g))
}

/// Swift `Character.isLowercase`.
fn is_lowercase(g: &str) -> bool {
    single(g).is_some_and(char::is_lowercase) || (nfc_eq(g, &lower(g)) && is_cased(g))
}

/// Port of `vocabularyTerms` (`Vocabulary.swift:76`).
pub fn vocabulary_terms(text: String) -> Result<Vec<String>, String> {
    Ok(Vocabulary::parse(&text).terms)
}

/// Port of `vocabularyApply` (`Vocabulary.swift:79`).
pub fn vocabulary_apply(text: String, s: String) -> Result<String, String> {
    Ok(Vocabulary::parse(&text).apply(&s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse() {
        let v = Vocabulary::parse(
            "# коментар\nLaravel\nшел, шела = Shell\n= Swift\nкотлін =\nShell\r\n a == b ",
        );
        assert_eq!(v.terms, ["Laravel", "Shell", "Swift", "котлін", "= b"]);
        assert_eq!(v.fixes.len(), 3);
        assert_eq!(swift_split("==b", |g| g == "=", 1), ["b"]);
        assert_eq!(swift_split("=a=b", |g| g == "=", 1), ["a", "b"]);
    }

    #[test]
    fn lone_equals_lines_are_skipped() {
        let v = Vocabulary::parse("=\n = \n==\nShell");
        assert_eq!(v.terms, ["Shell"]);
        assert!(v.fixes.is_empty());
    }

    #[test]
    fn apply() {
        let v = Vocabulary::parse("шел, шела = Shell\nайфон = iPhone\nß = SS\nапи = API");
        assert_eq!(
            v.apply("Открой шел, ШЕЛА и шелл."),
            "Открой Shell, Shell и шелл."
        );
        assert_eq!(v.apply("Айфон и айфон"), "IPhone и iPhone");
        assert_eq!(v.apply("ß SS ss sß"), "SS SS SS sß");
        assert_eq!(v.apply("апи123 апи-ключ (апи)"), "апи123 API-ключ (API)");
        assert!(is_uppercase("Е\u{301}") && !is_uppercase("1") && is_lowercase("е"));
    }
}
