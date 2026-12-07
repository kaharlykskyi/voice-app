//! The Rust port of `Silence.swift`: where a recording has voice (`VoiceActivity`, 20 ms frames
//! against a threshold above the noise floor) and dropping «thanks for watching» phrases that
//! the recognizer heard in silence (`Hallucinations`).
//!
//! The DSP mirrors Swift's `Float` (f32) arithmetic in the same order, so results are bit-identical.
//! Swift semantics kept on purpose: `max`/`min` keep NaN the way Swift's do; `Int(Double)` traps
//! (here: panic); words split on clusters whose first scalar is whitespace; `lowercased()` maps
//! each scalar on its own; strings compare by canonical equivalence (NFC here).

#![forbid(unsafe_code)]

use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

const WAV_RATE: f64 = 16000.0;

/// Swift `max(x, y)`: `y >= x ? y : x`.
fn swift_max<T: PartialOrd>(x: T, y: T) -> T {
    if y >= x { y } else { x }
}

/// Swift `min(x, y)`: `y < x ? y : x`.
fn swift_min<T: PartialOrd>(x: T, y: T) -> T {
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

/// Where a recording has voice: loudness of 20 ms frames against a threshold above the noise floor.
pub struct VoiceActivity {
    rms: Vec<f32>,
    threshold: f32,
    ignore_until: f64,
}

impl VoiceActivity {
    pub const FRAME: f64 = 0.02;

    /// `ignore_first`: seconds at the start not to count as voice (the start sound plays there).
    pub fn new(samples: &[i16], ignore_first: f64) -> Self {
        let w = (WAV_RATE * Self::FRAME) as usize;
        let rms: Vec<f32> = samples
            .chunks_exact(w)
            .map(|frame| {
                let mut sum: f32 = 0.0;
                for &s in frame {
                    let v = f32::from(s) / 32768.0;
                    sum += v * v;
                }
                (sum / w as f32).sqrt()
            })
            .collect();
        let mut sorted = rms.clone();
        sorted.sort_by(f32::total_cmp);
        let floor = sorted.get(sorted.len() / 10).copied().unwrap_or(0.0);
        // +12 dB over the noise, but between −46 and −30 dB
        let threshold = swift_min(swift_max(floor * 4.0, 0.005), 0.03);
        VoiceActivity {
            rms,
            threshold,
            ignore_until: ignore_first,
        }
    }

    pub fn duration(&self) -> f64 {
        self.rms.len() as f64 * Self::FRAME
    }

    /// Seconds of voice between `t0` and `t1` (`f64::INFINITY`: to the end).
    pub fn voiced(&self, t0: f64, t1: f64) -> f64 {
        let a = swift_int((swift_max(t0, self.ignore_until) / Self::FRAME).floor()).max(0);
        let b = swift_int((swift_min(t1, self.duration()) / Self::FRAME).ceil())
            .min(self.rms.len() as i64);
        if a >= b {
            return 0.0;
        }
        let n = self.rms[a as usize..b as usize]
            .iter()
            .filter(|&&r| r > self.threshold)
            .count();
        n as f64 * Self::FRAME
    }

    /// Share of voice in the span (0…1).
    pub fn voiced_share(&self, t0: f64, t1: f64) -> f64 {
        self.voiced(t0, t1) / swift_max(Self::FRAME, t1 - t0)
    }
}

/// A word with timestamps (seconds from the start of the recording).
pub struct Word {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

/// Phrases recognizers «hear» in silence (from training videos and subtitles).
pub const PHRASES: [&str; 29] = [
    "дякую за перегляд",
    "дякуємо за перегляд",
    "дякую за увагу",
    "дякуємо за увагу",
    "дякую що дивилися",
    "дякую що подивилися",
    "дякую за те що дивилися",
    "підписуйтесь на канал",
    "підписуйтеся на канал",
    "ставте лайки",
    "до нових зустрічей",
    "до зустрічі",
    "продовження буде",
    "продовження далі",
    "субтитри створено спільнотою",
    "субтитри зроблені спільнотою amara org",
    "спасибо за просмотр",
    "спасибо за внимание",
    "подписывайтесь на канал",
    "продолжение следует",
    "до новых встреч",
    "субтитры сделал",
    "субтитры создавал",
    "редактор субтитров",
    "thank you for watching",
    "thanks for watching",
    "please subscribe",
    "subscribe to the channel",
    "subtitles by the amara org community",
];

/// `Hallucinations.norm`: lowercased, letters and numbers only (whole clusters, by their first scalar).
pub fn norm(w: &str) -> String {
    let lower: String = w.chars().flat_map(char::to_lowercase).collect();
    lower
        .graphemes(true)
        .filter(|g| {
            g.chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || c.is_numeric())
        })
        .collect()
}

/// `Hallucinations.tokens`: words split on whitespace, normalized, empty ones dropped.
pub fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    for g in s.graphemes(true) {
        if g.chars().next().is_some_and(char::is_whitespace) {
            out.push(norm(&word));
            word.clear();
        } else {
            word.push_str(g);
        }
    }
    out.push(norm(&word));
    out.retain(|t| !t.is_empty());
    out
}

/// Tokens in NFC, so `==` is Swift's canonical equivalence.
fn nfc(t: &str) -> String {
    t.nfc().collect()
}

/// `CharacterSet.whitespacesAndNewlines`: Z*, U+0009…U+000D and U+0085.
fn is_cs_whitespace_or_newline(c: char) -> bool {
    matches!(c, '\t'..='\r' | ' ' | '\u{85}' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}')
        || matches!(
            c,
            '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
        )
}

/// Removes made-up phrases that fell on silence. Returns the text and how many words were removed.
pub fn clean(text: &str, words: &[Word], vad: Option<&VoiceActivity>) -> (String, usize) {
    let Some(vad) = vad else {
        return (text.to_string(), 0);
    };
    let mut tokenized: Vec<Vec<String>> = PHRASES
        .iter()
        .map(|p| tokens(p).iter().map(|t| nfc(t)).collect())
        .collect();
    tokenized.sort_by_key(|p| std::cmp::Reverse(p.len())); // stable, like Swift's sort
    if words.is_empty() {
        // no timestamps: only the whole text at once
        let whole: Vec<String> = tokens(text).iter().map(|t| nfc(t)).collect();
        return if tokenized.contains(&whole) && vad.voiced(0.0, f64::INFINITY) < 1.0 {
            (String::new(), whole.len())
        } else {
            (text.to_string(), 0)
        };
    }
    let n: Vec<String> = words.iter().map(|w| nfc(&norm(&w.text))).collect();
    let mut keep = vec![true; words.len()];
    let mut removed = 0;
    for p in &tokenized {
        let mut i = 0;
        while i + p.len() <= n.len() {
            if keep[i] && n[i..i + p.len()] == p[..] {
                if vad.voiced_share(words[i].start, words[i + p.len() - 1].end) < 0.3 {
                    keep[i..i + p.len()].fill(false);
                    removed += p.len();
                }
                i += p.len();
            } else {
                i += 1;
            }
        }
    }
    if removed == 0 {
        return (text.to_string(), 0);
    }
    let rest: Vec<&str> = words
        .iter()
        .zip(&keep)
        .filter(|(_, k)| **k)
        .map(|(w, _)| w.text.as_str())
        .collect();
    (
        rest.join(" ")
            .trim_matches(is_cs_whitespace_or_newline)
            .to_string(),
        removed,
    )
}

fn to_i16(samples: &[i64]) -> Vec<i16> {
    // the bridge records only values that fit `Int16`
    samples.iter().map(|&s| s as i16).collect()
}

/// Port of `vadVoiced` (`Silence.swift:120`).
pub fn vad_voiced(
    samples: Vec<i64>,
    ignore_first: f64,
    t0: f64,
    t1: Option<f64>,
) -> Result<f64, String> {
    Ok(VoiceActivity::new(&to_i16(&samples), ignore_first).voiced(t0, t1.unwrap_or(f64::INFINITY)))
}

/// Port of `vadVoicedShare` (`Silence.swift:125`).
pub fn vad_voiced_share(
    samples: Vec<i64>,
    ignore_first: f64,
    t0: f64,
    t1: f64,
) -> Result<f64, String> {
    Ok(VoiceActivity::new(&to_i16(&samples), ignore_first).voiced_share(t0, t1))
}

/// Port of `hallucinationTokens` (`Silence.swift:130`).
pub fn hallucination_tokens(s: String) -> Result<Vec<String>, String> {
    Ok(tokens(&s))
}

/// Port of `cleanHallucinations` (`Silence.swift:134`): returns [text, removed words].
pub fn clean_hallucinations(
    text: String,
    words: Vec<String>,
    starts: Vec<f64>,
    ends: Vec<f64>,
    samples: Option<Vec<i64>>,
    ignore_first: f64,
) -> Result<Vec<String>, String> {
    let words: Vec<Word> = words
        .into_iter()
        .zip(starts.into_iter().zip(ends))
        .map(|(text, (start, end))| Word { text, start, end })
        .collect();
    let vad = samples.map(|s| VoiceActivity::new(&to_i16(&s), ignore_first));
    let (text, removed) = clean(&text, &words, vad.as_ref());
    Ok(vec![text, removed.to_string()])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(seconds: f64, amp: f64) -> Vec<i16> {
        (0..(seconds * WAV_RATE) as usize)
            .map(|i| (amp * 32767.0 * (i as f64 * 0.1).sin()) as i16)
            .collect()
    }

    #[test]
    fn voice_activity() {
        let mut s = vec![3i16; 16000];
        s.extend(tone(1.0, 0.2));
        let vad = VoiceActivity::new(&s, 0.0);
        assert_eq!(vad.duration(), 2.0);
        assert_eq!(vad.voiced(0.0, f64::INFINITY), 1.0);
        assert_eq!(vad.voiced(1.5, 1.7), 0.2);
        assert_eq!(vad.voiced_share(0.0, 1.0), 0.0);
        assert_eq!(VoiceActivity::new(&s, 1.5).voiced(0.0, f64::INFINITY), 0.5);
        assert_eq!(VoiceActivity::new(&[], 0.0).voiced(0.0, 10.0), 0.0);
    }

    #[test]
    fn tokens_and_clean() {
        assert_eq!(tokens("Дякую,  за ПЕРЕГЛЯД!"), ["дякую", "за", "перегляд"]);
        let silence = VoiceActivity::new(&vec![0i16; 48000], 0.0);
        assert_eq!(
            clean("Дякую за перегляд!", &[], Some(&silence)),
            (String::new(), 3)
        );
        assert_eq!(
            clean("Дякую за перегляд!", &[], None),
            ("Дякую за перегляд!".to_string(), 0)
        );
        let w = |t: &str, s: f64| Word {
            text: t.into(),
            start: s,
            end: s + 0.3,
        };
        let words = [
            w("Привіт.", 0.0),
            w("Дякую", 1.0),
            w("за", 1.4),
            w("перегляд.", 1.8),
        ];
        assert_eq!(
            clean("x", &words, Some(&silence)),
            ("Привіт.".to_string(), 3)
        );
    }
}
