//! settings.json — ті самі поля, що на Mac. Типові значення — ті, з якими Voice відшліфовано:
//! двічі правий Alt (на Mac — Option), смужка «Хвиля», звуки «Тихі клацання» на 15 %, мова диктовки — українська.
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
    /// warm, glass, wood, kalimba, drops, harp, synth, ticks, system, off
    pub sound_set: String,
    /// 0…1
    pub sound_volume: f64,
    /// мова диктовки: "uk" — українська (типово), "ru" — російська
    pub language: String,
    pub credit: Option<CreditCheck>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            trigger: "ropt".into(),
            style: "wave".into(),
            sound_set: "ticks".into(),
            sound_volume: 0.15,
            language: "uk".into(),
            credit: None,
        }
    }
}

impl Settings {
    pub fn load() -> Settings {
        let mut s = Settings::default();
        let Ok(d) = std::fs::read(crate::paths::settings_path()) else { return s };
        let Ok(o) = serde_json::from_slice::<Value>(&d) else { return s };
        if let Some(v) = o["trigger"].as_str() {
            s.trigger = v.into();
        }
        if let Some(v) = o["style"].as_str() {
            s.style = v.into();
        }
        if let Some(v) = o["sound_set"].as_str() {
            s.sound_set = v.into();
        } else if o["sounds"].as_bool() == Some(false) {
            s.sound_set = "off".into();
        }
        if let Some(v) = o["language"].as_str().filter(|v| *v == "uk" || *v == "ru") {
            s.language = v.into();
        }
        if let Some(v) = o["sound_volume"].as_f64() {
            s.sound_volume = v.clamp(0.0, 1.0);
        }
        if let (Some(usd), Some(at)) = (o["credit_usd"].as_f64(), o["credit_at"].as_str().and_then(parse_iso)) {
            s.credit = Some(CreditCheck { usd, at });
        }
        s
    }

    pub fn save(&self) {
        let v = json!({
            "trigger": self.trigger,
            "style": self.style,
            "sound_set": self.sound_set,
            "sound_volume": (self.sound_volume * 100.0).round() / 100.0,
            "language": self.language,
            "credit_usd": self.credit.as_ref().map(|c| (c.usd * 100.0).round() / 100.0),
            "credit_at": self.credit.as_ref().map(|c| iso(&c.at)),
        });
        let text = serde_json::to_string_pretty(&v).unwrap_or_default() + "\n";
        crate::paths::ensure_dirs();
        let _ = crate::paths::write_atomic(&crate::paths::settings_path(), text.as_bytes());
    }
}
