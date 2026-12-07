//! Звуки Voice: у кожному наборі чотири — старт, стоп, помилка, скасування. Свої, синтезовані (той самий код,
//! що на Mac, перенесений і звірений rust-anything), крім набору «Системні Windows».
use crate::audio::{Clip, CuePlayer};
use crate::model::Cue;
use std::collections::HashMap;

pub struct Sounds {
    pub set: String,
    pub volume: f64,
    clips: HashMap<(String, u8), Option<Clip>>,
    player: CuePlayer,
}

fn cue_index(c: Cue) -> u8 {
    match c {
        Cue::Start => 0,
        Cue::Stop => 1,
        Cue::Error => 2,
        Cue::Cancel => 3,
    }
}

impl Sounds {
    pub fn new(set: &str, volume: f64) -> Sounds {
        let mut s = Sounds { set: set.into(), volume, clips: HashMap::new(), player: CuePlayer::default() };
        s.use_set(set);
        s
    }

    /// Обрати набір: звуки синтезуються одразу, щоб старт звучав без затримки.
    pub fn use_set(&mut self, set: &str) {
        self.set = set.into();
        for c in Cue::ALL {
            let _ = self.clip(set, c);
        }
    }

    fn clip(&mut self, set: &str, c: Cue) -> Option<Clip> {
        if set == "off" || set == "system" {
            return None;
        }
        self.clips.entry((set.to_string(), cue_index(c))).or_insert_with(|| synth(set, c)).clone()
    }

    pub fn play(&mut self, c: Cue) {
        let set = self.set.clone();
        if set == "system" {
            crate::platform::play_system_sound(cue_index(c));
            return;
        }
        if let Some(clip) = self.clip(&set, c) {
            self.player.play(&clip, (0.8 * self.volume) as f32);
        }
    }

    /// Почути будь-який звук будь-якого набору (вікно «Звуки»). Повертає тривалість.
    pub fn audition(&mut self, set: &str, c: Cue) -> f64 {
        if set == "system" {
            crate::platform::play_system_sound(cue_index(c));
            return 0.6;
        }
        match self.clip(set, c) {
            Some(clip) => {
                self.player.audition(&clip, (0.8 * self.volume) as f32);
                clip.seconds()
            }
            None => 0.0,
        }
    }

    /// Скільки секунд на початку запису займає звук старту (його мікрофон теж чує) — там голос не шукаємо.
    pub fn chime_guard(&self) -> f64 {
        match self.set.as_str() {
            "off" => 0.0,
            "ticks" => 0.2,
            _ => 0.45,
        }
    }
}

/// Синтез звуку набору (перенесений із Sounds.swift через rust-anything).
fn synth(set: &str, c: Cue) -> Option<Clip> {
    let (rate, channels, data) = voice_core::sounds::synth(set, cue_index(c))?;
    Some(Clip { rate, channels, data: std::sync::Arc::new(data) })
}
