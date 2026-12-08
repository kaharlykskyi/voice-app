//! settings.json — ті самі поля, що на Mac. Типові значення — ті, з якими Voice відшліфовано:
//! двічі правий Alt (на Mac — Option), смужка «Хвиля» внизу посередині, звуки «Тихі клацання» на 15 %, мова диктовки й інтерфейсу —
//! українська, звук диктовок — до 300 МБ. Невідомі значення — типові.
use crate::time::{iso, parse_iso, Stamp};
use serde_json::{json, Value};

/// Залишок, переписаний із кабінету AssemblyAI, і коли.
#[derive(Clone, Debug, PartialEq)]
pub struct CreditCheck {
    pub usd: f64,
    pub at: Stamp,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// "ropt" — правий Alt, "lctrl" — лівий Ctrl, "lshift" — лівий Shift.
    pub trigger: String,
    /// "spectrum" | "tape" | "wave"
    pub style: String,
    /// де з'являється смужка: одне з [`BAR_POSITIONS`], типово "bottom_center"
    pub bar_position: String,
    /// warm, glass, wood, kalimba, drops, harp, synth, ticks, system, off
    pub sound_set: String,
    /// 0…1
    pub sound_volume: f64,
    /// мова диктовки: "uk" — українська (типово), "en" — англійська, "ru" — російська
    pub language: String,
    /// мова інтерфейсу: "uk" (типово) | "en" | "ru"
    pub ui_language: String,
    /// скільки місця може займати звук диктовок, МБ (двійкові); 0 — без обмежень
    pub audio_limit_mb: u32,
    pub credit: Option<CreditCheck>,
    /// з якої версії щойно оновились (нова версія покаже «Оновлено до …» один раз і зітре)
    pub updated_from: Option<String>,
}

/// Мови, які знає Voice (і для диктовки, і для інтерфейсу).
pub const LANGUAGES: [&str; 3] = ["uk", "en", "ru"];
/// Де може з'являтися смужка (як BarPlace у voice-bar і на Mac): верхній ряд, потім нижній.
pub const BAR_POSITIONS: [&str; 6] = ["top_left", "top_center", "top_right", "bottom_left", "bottom_center", "bottom_right"];
/// Типовий ліміт звуку диктовок, МБ.
pub const DEFAULT_AUDIO_LIMIT_MB: u32 = 300;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            trigger: "ropt".into(),
            style: "wave".into(),
            bar_position: "bottom_center".into(),
            sound_set: "ticks".into(),
            sound_volume: 0.15,
            language: "uk".into(),
            ui_language: "uk".into(),
            audio_limit_mb: DEFAULT_AUDIO_LIMIT_MB,
            credit: None,
            updated_from: None,
        }
    }
}

impl Settings {
    pub fn load() -> Settings {
        let Ok(d) = std::fs::read(crate::paths::settings_path()) else { return Settings::default() };
        match serde_json::from_slice::<Value>(&d) {
            Ok(o) => Settings::from_json(&o),
            Err(_) => Settings::default(),
        }
    }

    /// Налаштування з JSON settings.json; чого немає чи що невідоме — типове.
    pub fn from_json(o: &Value) -> Settings {
        let mut s = Settings::default();
        if let Some(v) = o["trigger"].as_str() {
            s.trigger = v.into();
        }
        if let Some(v) = o["style"].as_str() {
            s.style = v.into();
        }
        if let Some(v) = o["bar_position"].as_str().filter(|v| BAR_POSITIONS.contains(v)) {
            s.bar_position = v.into();
        }
        if let Some(v) = o["sound_set"].as_str() {
            s.sound_set = v.into();
        } else if o["sounds"].as_bool() == Some(false) {
            s.sound_set = "off".into();
        }
        if let Some(v) = o["language"].as_str().filter(|v| LANGUAGES.contains(v)) {
            s.language = v.into();
        }
        if let Some(v) = o["ui_language"].as_str().filter(|v| LANGUAGES.contains(v)) {
            s.ui_language = v.into();
        }
        if let Some(v) = o["audio_limit_mb"].as_u64().and_then(|v| u32::try_from(v).ok()) {
            s.audio_limit_mb = v;
        }
        if let Some(v) = o["sound_volume"].as_f64() {
            s.sound_volume = v.clamp(0.0, 1.0);
        }
        if let (Some(usd), Some(at)) = (o["credit_usd"].as_f64(), o["credit_at"].as_str().and_then(parse_iso)) {
            s.credit = Some(CreditCheck { usd, at });
        }
        s.updated_from = o["updated_from"].as_str().map(str::trim).filter(|v| !v.is_empty()).map(String::from);
        s
    }

    pub fn save(&self) {
        let v = json!({
            "trigger": self.trigger,
            "style": self.style,
            "bar_position": self.bar_position,
            "sound_set": self.sound_set,
            "sound_volume": (self.sound_volume * 100.0).round() / 100.0,
            "language": self.language,
            "ui_language": self.ui_language,
            "audio_limit_mb": self.audio_limit_mb,
            "credit_usd": self.credit.as_ref().map(|c| (c.usd * 100.0).round() / 100.0),
            "credit_at": self.credit.as_ref().map(|c| iso(&c.at)),
            "updated_from": self.updated_from,
        });
        let text = serde_json::to_string_pretty(&v).unwrap_or_default() + "\n";
        crate::paths::ensure_dirs();
        let _ = crate::paths::write_atomic(&crate::paths::settings_path(), text.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_keys_and_defaults() {
        let d = Settings::from_json(&json!({}));
        assert_eq!((d.language.as_str(), d.ui_language.as_str(), d.audio_limit_mb), ("uk", "uk", 300));
        let s = Settings::from_json(&json!({"language": "en", "ui_language": "ru", "audio_limit_mb": 0}));
        assert_eq!((s.language.as_str(), s.ui_language.as_str(), s.audio_limit_mb), ("en", "ru", 0));
        let s = Settings::from_json(&json!({"language": "de", "ui_language": 5, "audio_limit_mb": -100}));
        assert_eq!((s.language.as_str(), s.ui_language.as_str(), s.audio_limit_mb), ("uk", "uk", 300));
        let s = Settings::from_json(&json!({"audio_limit_mb": "big"}));
        assert_eq!(s.audio_limit_mb, 300);
    }

    #[test]
    fn bar_position() {
        assert_eq!(Settings::from_json(&json!({})).bar_position, "bottom_center");
        assert_eq!(Settings::from_json(&json!({"bar_position": "top_left"})).bar_position, "top_left");
        assert_eq!(Settings::from_json(&json!({"bar_position": "middle"})).bar_position, "bottom_center");
        assert_eq!(Settings::from_json(&json!({"bar_position": 3})).bar_position, "bottom_center");
    }

    #[test]
    fn updated_from() {
        assert_eq!(Settings::from_json(&json!({})).updated_from, None);
        assert_eq!(Settings::from_json(&json!({"updated_from": null})).updated_from, None);
        assert_eq!(Settings::from_json(&json!({"updated_from": ""})).updated_from, None);
        assert_eq!(Settings::from_json(&json!({"updated_from": "1.2.0"})).updated_from.as_deref(), Some("1.2.0"));
    }
}
