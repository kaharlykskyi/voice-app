//! The Rust port of `Usage.swift`: AssemblyAI credit amounts and spoken time, as the statistics
//! page shows them («$49,80», «2 год 13 хв»), and reading an amount the user typed in.
//!
//! Swift semantics kept on purpose: `Int(Double)` traps on NaN, infinity and huge values (here:
//! panic); `String(format: "%.2f")` is C `printf` (`nan`); the regex `\d` is any Unicode decimal
//! digit, while `Double(String)` reads only ASCII ones.

#![forbid(unsafe_code)]

use std::sync::LazyLock;

use regex::Regex;

const NBSP: &str = "\u{00A0}";

static AMOUNT: LazyLock<Regex> = LazyLock::new(|| {
    // INFALLIBLE: a fixed pattern that compiles
    Regex::new(r"\d+([.,]\d+)?").expect("amount pattern")
});

/// Swift `Int(x)` for a `Double`: truncates, traps on NaN, infinity and values out of range.
fn swift_int(x: f64) -> i64 {
    let limit = -(i64::MIN as f64);
    if !(-limit..limit).contains(&x) {
        // INFALLIBLE: Swift traps on this conversion; the bridge turns this panic into the same trap
        panic!("Fatal error: Double value cannot be converted to Int");
    }
    x as i64
}

/// Port of `parseUsd` (`Usage.swift:12`): «$49.72 credits remaining», «49,72» → 49.72.
pub fn parse_usd(s: String) -> Result<Option<f64>, String> {
    let Some(m) = AMOUNT.find(&s) else {
        return Ok(None);
    };
    let t = m.as_str().replace(',', ".");
    // `Double(String)` reads ASCII digits only, like `str::parse` on this shape
    Ok(if t.is_ascii() { t.parse().ok() } else { None })
}

/// Port of `usd` (`Usage.swift:18`): 49.8 → «$49,80», 50 → «$50», 0.004 → «<$0,01».
pub fn usd(v: f64) -> Result<String, String> {
    if v > 0.0 && v < 0.005 {
        return Ok("<$0,01".into());
    }
    if v == v.round() {
        return Ok(format!("${}", swift_int(v)));
    }
    let s = if v.is_nan() {
        "nan".to_string()
    } else {
        format!("{v:.2}")
    };
    Ok(format!("${}", s.replace('.', ",")))
}

/// Port of `spokenTime` (`Usage.swift:25`): 45 → «45 с», 754 → «12 хв», 7980 → «2 год 13 хв».
pub fn spoken_time(s: f64) -> Result<String, String> {
    let t = swift_int(s.round());
    if t < 60 {
        return Ok(format!("{t}{NBSP}с"));
    }
    let m = t / 60;
    if m < 60 {
        return Ok(format!("{m}{NBSP}хв"));
    }
    Ok(if m % 60 == 0 {
        format!("{}{NBSP}год", m / 60)
    } else {
        format!("{}{NBSP}год {}{NBSP}хв", m / 60, m % 60)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts() {
        assert_eq!(
            parse_usd("$49.72 credits remaining".into()).unwrap(),
            Some(49.72)
        );
        assert_eq!(parse_usd("49,72".into()).unwrap(), Some(49.72));
        assert_eq!(parse_usd("немає".into()).unwrap(), None);
        assert_eq!(parse_usd("١٢".into()).unwrap(), None);
        assert_eq!(usd(49.8).unwrap(), "$49,80");
        assert_eq!(usd(50.0).unwrap(), "$50");
        assert_eq!(usd(0.004).unwrap(), "<$0,01");
        assert_eq!(usd(f64::NAN).unwrap(), "$nan");
    }

    #[test]
    fn times() {
        assert_eq!(spoken_time(45.0).unwrap(), "45\u{A0}с");
        assert_eq!(spoken_time(754.0).unwrap(), "12\u{A0}хв");
        assert_eq!(spoken_time(7980.0).unwrap(), "2\u{A0}год 13\u{A0}хв");
        assert_eq!(spoken_time(7200.0).unwrap(), "2\u{A0}год");
        assert_eq!(spoken_time(59.5).unwrap(), "1\u{A0}хв");
    }
}
