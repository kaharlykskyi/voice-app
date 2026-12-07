//! Час: ISO 8601 з поясом (як ISO8601DateFormatter на Mac), мітка файлу «yyyyMMdd-HHmmss», монотонний годинник.
use chrono::{DateTime, Local, SecondsFormat};
use std::sync::OnceLock;
use std::time::Instant;

pub type Stamp = DateTime<Local>;

pub fn now() -> Stamp {
    Local::now()
}

/// «2026-12-07T19:37:27+04:00» (UTC — «…Z»).
pub fn iso(d: &Stamp) -> String {
    d.to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn parse_iso(s: &str) -> Option<Stamp> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Local))
}

/// «20261207-193727» — так звуться файли звуку й id диктовок.
pub fn file_stamp(d: &Stamp) -> String {
    d.format("%Y%m%d-%H%M%S").to_string()
}

/// Секунди від старту програми (як monoNow() на Mac: не стрибає, коли переводять годинник).
pub fn mono_now() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// Мілісекунди від моменту `t` (mono_now()).
pub fn ms_since(t: f64) -> i64 {
    ((mono_now() - t) * 1000.0).round() as i64
}
