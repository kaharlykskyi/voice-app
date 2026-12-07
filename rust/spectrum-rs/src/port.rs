//! The Rust port of `Spectrum.swift`: the voice spectrum for the «Спектр» bar — 28 bands from
//! 100 Hz to 7 kHz (two-pole resonators, log spacing), as dB per chunk of 16-bit samples and as
//! 0…1 levels for drawing.
//!
//! The filters run in `f32` with Swift's operation order, so results are bit-identical; the
//! coefficients are computed in `f64` and rounded to `f32`, as in Swift.

#![forbid(unsafe_code)]

const WAV_RATE: f64 = 16000.0;

/// Band energies and levels for a stream of 16 kHz mono samples; the filters keep their state
/// from one chunk to the next.
pub struct SpectrumAnalyzer {
    b0: Vec<f32>,
    a1: Vec<f32>,
    a2: Vec<f32>,
    x1: Vec<f32>,
    x2: Vec<f32>,
    y1: Vec<f32>,
    y2: Vec<f32>,
    tilt: Vec<f32>,
}

impl SpectrumAnalyzer {
    pub const BANDS: usize = 28;
    /// dB → 0…1 (tuned on the user's recordings).
    pub const FLOOR_DB: f32 = -55.0;
    pub const RANGE_DB: f32 = 36.0;

    /// Band centers, Hz: 100 · 70^(i/27).
    pub fn centers() -> Vec<f64> {
        (0..Self::BANDS)
            .map(|i| 100.0 * 70f64.powf(i as f64 / (Self::BANDS - 1) as f64))
            .collect()
    }

    /// The analyzer the app uses: 16 kHz, Q = 5.5.
    pub fn new() -> Self {
        Self::with(WAV_RATE, 5.5)
    }

    pub fn with(rate: f64, q: f64) -> Self {
        let centers = Self::centers();
        let (mut b0, mut a1, mut a2) = (Vec::new(), Vec::new(), Vec::new());
        for &fc in &centers {
            let w0 = 2.0 * std::f64::consts::PI * fc / rate;
            let alpha = w0.sin() / (2.0 * q);
            let a0 = 1.0 + alpha;
            b0.push((alpha / a0) as f32);
            a1.push((-2.0 * w0.cos() / a0) as f32);
            a2.push(((1.0 - alpha) / a0) as f32);
        }
        let zeros = vec![0f32; Self::BANDS];
        // speech gets quieter with pitch: lift the top a little so sibilants show
        let tilt = centers
            .iter()
            .map(|&c| (4.0 * (c / 250.0).log2()) as f32)
            .collect();
        SpectrumAnalyzer {
            b0,
            a1,
            a2,
            x1: zeros.clone(),
            x2: zeros.clone(),
            y1: zeros.clone(),
            y2: zeros,
            tilt,
        }
    }

    /// Energy of each band over the chunk, dB (with the tilt).
    pub fn energies(&mut self, p: &[i16]) -> Vec<f32> {
        let mut out = vec![0f32; Self::BANDS];
        if p.is_empty() {
            return out;
        }
        for (b, o) in out.iter_mut().enumerate() {
            let (k0, k1, k2) = (self.b0[b], self.a1[b], self.a2[b]);
            let (mut sx1, mut sx2, mut sy1, mut sy2) =
                (self.x1[b], self.x2[b], self.y1[b], self.y2[b]);
            let mut sum: f32 = 0.0;
            for &s in p {
                let x = f32::from(s) / 32768.0;
                let y = k0 * (x - sx2) - k1 * sy1 - k2 * sy2;
                sx2 = sx1;
                sx1 = x;
                sy2 = sy1;
                sy1 = y;
                sum += y * y;
            }
            (self.x1[b], self.x2[b], self.y1[b], self.y2[b]) = (sx1, sx2, sy1, sy2);
            *o = 10.0 * (sum / p.len() as f32 + 1e-12).log10() + self.tilt[b];
        }
        out
    }

    /// The same, as 0…1 for drawing.
    pub fn levels(&mut self, p: &[i16]) -> Vec<f32> {
        self.energies(p)
            .into_iter()
            .map(|e| {
                // Swift's `min(1, max(0, v))`
                let v = (e - Self::FLOOR_DB) / Self::RANGE_DB;
                let v = if v >= 0.0 { v } else { 0.0 };
                if v < 1.0 { v } else { 1.0 }
            })
            .collect()
    }
}

impl Default for SpectrumAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

/// One analyzer over the samples cut into chunks of `chunk`; the chunks' results one after another.
fn chunks(
    samples: &[i64],
    chunk: i64,
    f: fn(&mut SpectrumAnalyzer, &[i16]) -> Vec<f32>,
) -> Vec<f64> {
    if chunk <= 0 {
        return Vec::new();
    }
    // the bridge records only values that fit `Int16`
    let samples: Vec<i16> = samples.iter().map(|&s| s as i16).collect();
    let mut an = SpectrumAnalyzer::new();
    samples
        .chunks(usize::try_from(chunk).unwrap_or(usize::MAX))
        .flat_map(|p| f(&mut an, p))
        .map(f64::from)
        .collect()
}

/// Port of `spectrumEnergies` (`Spectrum.swift:58`).
pub fn spectrum_energies(samples: Vec<i64>, chunk: i64) -> Result<Vec<f64>, String> {
    Ok(chunks(&samples, chunk, SpectrumAnalyzer::energies))
}

/// Port of `spectrumLevels` (`Spectrum.swift:63`).
pub fn spectrum_levels(samples: Vec<i64>, chunk: i64) -> Result<Vec<f64>, String> {
    Ok(chunks(&samples, chunk, SpectrumAnalyzer::levels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands() {
        let c = SpectrumAnalyzer::centers();
        assert_eq!(c.len(), 28);
        assert_eq!(c[0], 100.0);
        assert!((c[27] - 7000.0).abs() < 1e-6);
    }

    #[test]
    fn silence_and_tone() {
        let mut an = SpectrumAnalyzer::new();
        let e = an.energies(&[0; 341]);
        assert_eq!(e[0], 10.0 * 1e-12f32.log10() + an.tilt[0]);
        assert_eq!(an.levels(&[0; 341]), vec![0.0; 28]);
        let tone: Vec<i16> = (0..2048)
            .map(|i| (8000.0 * (i as f64 * 0.0393).sin()) as i16)
            .collect();
        let l = SpectrumAnalyzer::new().levels(&tone);
        let loudest = (0..28).max_by(|&a, &b| l[a].total_cmp(&l[b])).unwrap_or(0);
        assert_eq!(loudest, 0, "a 100 Hz tone is loudest in the lowest band");
        assert!(an.energies(&[]).iter().all(|&v| v == 0.0));
    }

    #[test]
    fn entry_points() {
        assert!(spectrum_levels(vec![1, 2, 3], 0).unwrap().is_empty());
        assert_eq!(spectrum_energies(vec![0; 10], 4).unwrap().len(), 3 * 28);
    }
}
