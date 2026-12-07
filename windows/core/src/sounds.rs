//! Звуки наборів (старт/стоп/помилка/скасування) — синтез із Sounds.swift, перенесений rust-anything і звірений
//! з оригіналом байт у байт (../../shared/ported/sounds-rs). Повертає (частота, канали, семпли f32 -1…1, канали перемежовано).
use crate::ported::sounds::{Cue, SoundSet};

pub fn synth(set: &str, cue: u8) -> Option<(u32, u16, Vec<f32>)> {
    let set = SoundSet::from_name(set)?;
    if matches!(set, SoundSet::System | SoundSet::Off) {
        return None;
    }
    let cue = Cue::from_name(["start", "stop", "error", "cancel"].get(cue as usize)?)?;
    let wav = set.wav(cue);
    if wav.len() < 44 {
        return None;
    }
    let channels = u16::from_le_bytes([wav[22], wav[23]]);
    let rate = u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]);
    let data = crate::wav::wav_samples(&wav)?;
    Some((rate, channels, data.iter().map(|&v| v as f32 / 32768.0).collect()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_set_has_sounds() {
        for set in ["warm", "glass", "wood", "kalimba", "drops", "harp", "synth", "ticks"] {
            for cue in 0..4 {
                let (rate, ch, d) = super::synth(set, cue).expect("звук");
                assert!(rate == 48000 && ch == 2 && d.len() > 1000, "{set} {cue}");
            }
        }
        assert!(super::synth("off", 0).is_none());
    }
}
