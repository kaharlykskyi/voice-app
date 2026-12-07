//! The Rust port of `Sounds.swift`'s synthesis: Voice's own sounds, made here (no foreign files).
//! Every set has four cues: start — two notes up, stop — two down, error — two low, cancel — one
//! quiet. All share a soft attack, notes that are released (not held), a little room (reverb) and
//! stereo (the channels differ slightly in pitch). The result is a 48 kHz stereo 16-bit WAV.
//!
//! Each operation mirrors Swift's, in the same order and precision (`Double` → `f64`, `Float` →
//! `f32`, no fused multiply-add), so the WAV bytes are identical on the same math library.
//! Swift's `Float` literals pass through `Double` first (arm64), hence the `as f32` casts below.

#![forbid(unsafe_code)]

use std::f64::consts::PI;

/// What a sound is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cue {
    Start,
    Stop,
    Error,
    Cancel,
}

/// A set of sounds. `System` (macOS sounds) and `Off` have no synthesis of their own: as WAV
/// they fall back to `Warm`, as in the original.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SoundSet {
    Warm,
    Glass,
    Wood,
    Kalimba,
    Drops,
    Harp,
    Synth,
    Ticks,
    System,
    Off,
}

impl Cue {
    /// The Swift `rawValue`.
    pub fn from_name(s: &str) -> Option<Cue> {
        Some(match s {
            "start" => Cue::Start,
            "stop" => Cue::Stop,
            "error" => Cue::Error,
            "cancel" => Cue::Cancel,
            _ => return None,
        })
    }
}

impl SoundSet {
    /// The Swift `rawValue`.
    pub fn from_name(s: &str) -> Option<SoundSet> {
        use SoundSet::*;
        let all = [
            Warm, Glass, Wood, Kalimba, Drops, Harp, Synth, Ticks, System, Off,
        ];
        let names = [
            "warm", "glass", "wood", "kalimba", "drops", "harp", "synth", "ticks", "system", "off",
        ];
        names.iter().position(|&n| n == s).map(|i| all[i])
    }

    /// WAV of cue `c` in this set (48 kHz, stereo, 16 bit).
    pub fn wav(self, c: Cue) -> Vec<u8> {
        use Cue::*;
        use SoundSet as S;
        let (a3, f3, cs3, e3) = (220.0, 174.61, 138.59, 164.81);
        let (d4, ds4, e4, cs4, f4, g4, as3) =
            (293.66, 311.13, 329.63, 277.18, 349.23, 392.0, 233.08);
        let (a4, c5, d5, e5, f5, g5, a5) = (440.0, 523.25, 587.33, 659.25, 698.46, 783.99, 880.0);
        let (c6, e6) = (1046.5, 1318.51);
        let mut x = Synth::new(1.3);
        let (wet, room, peak) = match (self, c) {
            // Кришталеві
            (S::Glass, Start) => {
                x.glass(a5, 0.0, 1.0, 0.55, -0.2);
                x.glass(e6, 0.075, 0.8, 0.6, 0.2);
                (0.32, 0.35, 0.42)
            }
            (S::Glass, Stop) => {
                x.glass(e6, 0.0, 0.8, 0.5, 0.2);
                x.glass(a5, 0.075, 1.0, 0.55, -0.2);
                (0.3, 0.35, 0.38)
            }
            (S::Glass, Error) => {
                x.wood(ds4, 0.0, 1.0, 0.18, -0.1);
                x.wood(as3, 0.15, 1.0, 0.24, 0.1);
                (0.22, 0.25, 0.48)
            }
            (S::Glass, Cancel) => {
                x.glass(a5, 0.0, 0.6, 0.12, 0.0);
                (0.2, 0.22, 0.26)
            }
            // Дерево
            (S::Wood, Start) => {
                x.wood(c5, 0.0, 1.0, 0.25, -0.2);
                x.wood(g5, 0.085, 0.9, 0.28, 0.2);
                (0.22, 0.25, 0.48)
            }
            (S::Wood, Stop) => {
                x.wood(g5, 0.0, 0.9, 0.24, 0.2);
                x.wood(c5, 0.085, 1.0, 0.27, -0.2);
                (0.22, 0.25, 0.44)
            }
            (S::Wood, Error) => {
                x.wood(e4, 0.0, 1.0, 0.16, -0.1);
                x.wood(cs4, 0.14, 1.0, 0.2, 0.1);
                (0.2, 0.25, 0.48)
            }
            (S::Wood, Cancel) => {
                x.wood(a5, 0.0, 0.7, 0.06, 0.0);
                (0.15, 0.22, 0.28)
            }
            // Калімба
            (S::Kalimba, Start) => {
                x.kalimba(d5, 0.0, 1.0, 0.35, -0.2);
                x.kalimba(a5, 0.08, 0.85, 0.4, 0.2);
                (0.3, 0.3, 0.46)
            }
            (S::Kalimba, Stop) => {
                x.kalimba(a5, 0.0, 0.85, 0.3, 0.2);
                x.kalimba(d5, 0.08, 1.0, 0.38, -0.2);
                (0.3, 0.3, 0.42)
            }
            (S::Kalimba, Error) => {
                x.kalimba(f4, 0.0, 1.0, 0.22, -0.1);
                x.kalimba(d4, 0.13, 1.0, 0.26, 0.1);
                (0.25, 0.25, 0.48)
            }
            (S::Kalimba, Cancel) => {
                x.kalimba(e5, 0.0, 0.6, 0.1, 0.0);
                (0.2, 0.22, 0.26)
            }
            // Краплі
            (S::Drops, Start) => {
                x.drop(a5, 0.0, 1.0, 0.07, 0.45, -0.2);
                x.drop(e6, 0.07, 0.85, 0.08, 0.45, 0.2);
                (0.25, 0.3, 0.45)
            }
            (S::Drops, Stop) => {
                x.drop(e6, 0.0, 0.85, 0.07, 0.45, 0.2);
                x.drop(a5, 0.07, 1.0, 0.08, 0.45, -0.2);
                (0.25, 0.3, 0.42)
            }
            (S::Drops, Error) => {
                x.drop(g4, 0.0, 1.0, 0.1, -0.35, -0.1);
                x.drop(ds4, 0.12, 1.0, 0.12, -0.35, 0.1);
                (0.22, 0.25, 0.48)
            }
            (S::Drops, Cancel) => {
                x.drop(c6, 0.0, 0.6, 0.05, 0.45, 0.0);
                (0.18, 0.22, 0.26)
            }
            // Струна
            (S::Harp, Start) => {
                x.pluck(c5, 0.0, 1.0, 0.996, 0.3, -0.2);
                x.pluck(g5, 0.09, 0.85, 0.996, 0.3, 0.2);
                (0.28, 0.3, 0.48)
            }
            (S::Harp, Stop) => {
                x.pluck(g5, 0.0, 0.85, 0.996, 0.3, 0.2);
                x.pluck(c5, 0.09, 1.0, 0.996, 0.3, -0.2);
                (0.28, 0.3, 0.44)
            }
            (S::Harp, Error) => {
                x.pluck(e3, 0.0, 1.0, 0.993, 0.3, -0.1);
                x.pluck(cs3, 0.14, 1.0, 0.993, 0.3, 0.1);
                (0.22, 0.25, 0.5)
            }
            (S::Harp, Cancel) => {
                x.pluck(a4, 0.0, 0.6, 0.985, 0.3, 0.0);
                (0.18, 0.22, 0.28)
            }
            // Синтезатор
            (S::Synth, Start) => {
                x.analog(f5, 0.0, 1.0, 0.18, -0.15, 0.0);
                x.analog(c6, 0.085, 0.85, 0.2, 0.15, 0.0);
                (0.3, 0.3, 0.42)
            }
            (S::Synth, Stop) => {
                x.analog(c6, 0.0, 0.85, 0.16, 0.15, 0.0);
                x.analog(f5, 0.085, 1.0, 0.2, -0.15, 0.0);
                (0.3, 0.3, 0.4)
            }
            (S::Synth, Error) => {
                x.analog(a3, 0.0, 1.0, 0.22, 0.0, 0.12);
                x.analog(f3, 0.15, 1.0, 0.26, 0.0, 0.12);
                (0.25, 0.25, 0.46)
            }
            (S::Synth, Cancel) => {
                x.analog(c5, 0.0, 0.6, 0.07, 0.0, 0.0);
                (0.2, 0.22, 0.24)
            }
            // Тихі клацання
            (S::Ticks, Start) => {
                x.tick(1400.0, 0.0, 1.0, -0.2);
                x.tick(2100.0, 0.06, 0.8, 0.2);
                (0.08, 0.15, 0.38)
            }
            (S::Ticks, Stop) => {
                x.tick(2100.0, 0.0, 0.8, 0.2);
                x.tick(1400.0, 0.06, 1.0, -0.2);
                (0.08, 0.15, 0.36)
            }
            (S::Ticks, Error) => {
                x.tick(500.0, 0.0, 1.0, 0.0);
                x.tick(500.0, 0.09, 1.0, 0.0);
                (0.08, 0.15, 0.42)
            }
            (S::Ticks, Cancel) => {
                x.tick(1000.0, 0.0, 0.6, 0.0);
                (0.06, 0.15, 0.22)
            }
            // Теплі (типові); також запасний варіант для «Системних» і «Без звуків»
            (_, Start) => {
                x.ep(c5, 0.0, 1.0, 0.3, -0.2);
                x.ep(g5, 0.09, 0.85, 0.36, 0.2);
                x.sine(c5 / 2.0, 0.0, 0.12, 0.15);
                (0.28, 0.25, 0.5)
            }
            (_, Stop) => {
                x.ep(g5, 0.0, 0.85, 0.26, 0.2);
                x.ep(c5, 0.09, 1.0, 0.34, -0.2);
                (0.25, 0.25, 0.44)
            }
            (_, Error) => {
                x.wood(e4, 0.0, 1.0, 0.16, -0.1);
                x.wood(cs4, 0.14, 1.0, 0.2, 0.1);
                (0.2, 0.25, 0.48)
            }
            (_, Cancel) => {
                x.wood(a4, 0.0, 0.8, 0.07, 0.0);
                (0.15, 0.22, 0.3)
            }
        };
        x.finish(wet, room, peak as f32)
    }
}

/// Swift `max(x, y)`: `y >= x ? y : x`.
fn smax<T: PartialOrd>(x: T, y: T) -> T {
    if y >= x { y } else { x }
}

/// Swift `min(x, y)`: `y < x ? y : x`.
fn smin<T: PartialOrd>(x: T, y: T) -> T {
    if y < x { y } else { x }
}

const SR: f64 = 48000.0;
/// The channels differ in pitch by ±2 cents — the sound gets space.
const DETUNE: f64 = 0.0012;

struct Synth {
    l: Vec<f32>,
    r: Vec<f32>,
}

fn gains(pan: f64, amp: f64) -> (f64, f64) {
    (
        ((pan + 1.0) * PI / 4.0).cos() * amp,
        ((pan + 1.0) * PI / 4.0).sin() * amp,
    )
}

fn hold_for(decay: f64) -> f64 {
    smin(0.45, decay * 1.1)
}

fn exp(x: f64) -> f64 {
    x.exp()
}

fn sin(x: f64) -> f64 {
    x.sin()
}

impl Synth {
    fn new(seconds: f64) -> Self {
        let n = (seconds * SR) as usize;
        Synth {
            l: vec![0.0; n],
            r: vec![0.0; n],
        }
    }

    fn n(&self) -> usize {
        self.l.len()
    }

    /// `hold` — how long the note sounds freely; then it fades fast, like a released key.
    fn render(
        &mut self,
        t0: f64,
        amp: f64,
        pan: f64,
        until: f64,
        hold: f64,
        voice: impl Fn(f64, f64) -> f64,
    ) {
        let s0 = (t0 * SR) as usize;
        let (gl, gr) = gains(pan, amp);
        let (fl, fr) = (1.0 - DETUNE, 1.0 + DETUNE);
        let end = self.n().min(s0 + (until * SR) as usize);
        for i in s0..end {
            let t = (i - s0) as f64 / SR;
            let release = if t < hold {
                1.0
            } else {
                exp(-(t - hold) / 0.09)
            };
            self.l[i] += (voice(t, fl) * gl * release) as f32;
            self.r[i] += (voice(t, fr) * gr * release) as f32;
        }
    }

    /// Electric piano: a body (FM 1:1, brightness fades — the sound warms) and a short tine.
    fn ep(&mut self, f: f64, t0: f64, amp: f64, decay: f64, pan: f64) {
        let hold = hold_for(decay);
        self.render(t0, amp, pan, hold + 0.6, hold, |t, k| {
            let env = (1.0 - exp(-t / 0.0025)) * exp(-t / decay);
            let w = 2.0 * PI * f * k * t;
            let body = 0.8 * sin(w + (1.5 * exp(-t / 0.09) + 0.22) * sin(w));
            let tine = 0.2 * exp(-t / 0.022) * sin(4.0 * w + 1.3 * sin(14.0 * w));
            (body + tine) * env
        });
    }

    /// Glass bell: partials 1 : 2.76 : 5.40 : 8.93, the higher fade faster.
    fn glass(&mut self, f: f64, t0: f64, amp: f64, decay: f64, pan: f64) {
        let partials = [
            (1.0, 1.0, 1.0),
            (2.756, 0.42, 0.55),
            (5.404, 0.16, 0.3),
            (8.933, 0.06, 0.18),
        ];
        let hold = hold_for(decay);
        self.render(t0, amp, pan, hold + 0.6, hold, |t, k| {
            let mut v = 0.0;
            for (ratio, a, d) in partials {
                v += a * exp(-t / (decay * d)) * sin(2.0 * PI * f * ratio * k * t);
            }
            v * (1.0 - exp(-t / 0.0015)) / 1.4
        });
    }

    /// Wooden knock (marimba): FM 1:4 with a very fast brightness decay and a short 4th harmonic.
    fn wood(&mut self, f: f64, t0: f64, amp: f64, decay: f64, pan: f64) {
        let hold = hold_for(decay);
        self.render(t0, amp, pan, hold + 0.6, hold, |t, k| {
            let env = (1.0 - exp(-t / 0.0012)) * exp(-t / decay);
            let w = 2.0 * PI * f * k * t;
            let v = 0.85 * sin(w + (2.6 * exp(-t / 0.006) + 0.25) * sin(3.98 * w))
                + 0.22 * exp(-t / 0.035) * sin(4.0 * w);
            v * env
        });
    }

    /// Kalimba: a pure body, a short inharmonic «ding» (≈6.2×) and a quiet ≈3× overtone.
    fn kalimba(&mut self, f: f64, t0: f64, amp: f64, decay: f64, pan: f64) {
        let hold = hold_for(decay);
        self.render(t0, amp, pan, hold + 0.6, hold, |t, k| {
            let w = 2.0 * PI * f * k * t;
            let env = (1.0 - exp(-t / 0.0015)) * exp(-t / decay);
            (sin(w) + 0.32 * exp(-t / 0.018) * sin(6.2 * w) + 0.1 * exp(-t / 0.06) * sin(2.98 * w))
                * env
                / 1.2
        });
    }

    /// Drop: the pitch jumps up (rise > 0) or falls (rise < 0) within ~20 ms, like a bubble.
    fn drop(&mut self, f: f64, t0: f64, amp: f64, decay: f64, rise: f64, pan: f64) {
        let tau = 0.02;
        self.render(t0, amp, pan, decay * 6.0 + 0.1, decay * 4.0, |t, k| {
            let phase = 2.0 * PI * f * k * (t - rise * tau * (1.0 - exp(-t / tau)));
            sin(phase) * (1.0 - exp(-t / 0.001)) * exp(-t / decay)
        });
    }

    /// Soft analog: two detuned saws into a closing filter (3.2 kHz → 0.7 kHz).
    /// `bend` > 0 — the note starts higher and slides down (for the error).
    fn analog(&mut self, f: f64, t0: f64, amp: f64, decay: f64, pan: f64, bend: f64) {
        let s0 = (t0 * SR) as usize;
        let hold = hold_for(decay);
        let end = self.n().min(s0 + ((hold + 0.6) * SR) as usize);
        let (gl, gr) = gains(pan, amp);
        let (mut p1, mut p2) = (0.0, 0.0);
        let (mut low_l, mut band_l, mut low_r, mut band_r) = (0.0, 0.0, 0.0, 0.0);
        let saw = |p: f64| {
            let mut s = 0.0;
            for h in 1..=10 {
                s += sin(f64::from(h) * p) / f64::from(h);
            }
            s * 0.55
        };
        for i in s0..end {
            let t = (i - s0) as f64 / SR;
            let fb = f * (1.0 + bend * exp(-t / 0.05));
            p1 += 2.0 * PI * fb * 0.996 / SR;
            p2 += 2.0 * PI * fb * 1.004 / SR;
            let (a, b) = (saw(p1), saw(p2));
            let cutoff = 700.0 + 2500.0 * exp(-t / 0.08);
            let fc = 2.0 * sin(PI * cutoff / SR);
            let (xl, xr) = (0.65 * a + 0.35 * b, 0.35 * a + 0.65 * b);
            low_l += fc * band_l;
            band_l += fc * (xl - low_l - 0.7 * band_l);
            low_r += fc * band_r;
            band_r += fc * (xr - low_r - 0.7 * band_r);
            let release = if t < hold {
                1.0
            } else {
                exp(-(t - hold) / 0.09)
            };
            let env = (1.0 - exp(-t / 0.004)) * exp(-t / decay) * release;
            self.l[i] += (low_l * env * gl) as f32;
            self.r[i] += (low_r * env * gr) as f32;
        }
    }

    /// Plucked string (Karplus–Strong): smoothed noise in a delay loop; `bright` — how bright the pluck.
    fn pluck(&mut self, f: f64, t0: f64, amp: f64, damping: f64, bright: f64, pan: f64) {
        let s0 = (t0 * SR) as usize;
        if s0 >= self.n() {
            return;
        }
        let size = smax(2, (SR / f - 0.5) as usize);
        let mut buf = vec![0.0f64; size];
        let mut seed = ((f * 1000.0) as i64 as u32) | 1;
        let mut prev = 0.0;
        for v in buf.iter_mut() {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let r = f64::from(seed) / f64::from(u32::MAX) * 2.0 - 1.0;
            prev += (0.25 + 0.75 * bright) * (r - prev);
            *v = prev;
        }
        let mean = buf.iter().fold(0.0, |s, v| s + v) / size as f64;
        buf.iter_mut().for_each(|v| *v -= mean);
        let (gl, gr) = gains(pan, amp);
        let mut idx = 0;
        for j in 0..(self.n() - s0).min((1.2 * SR) as usize) {
            let (a, b) = (buf[idx], buf[(idx + 1) % size]);
            buf[idx] = damping * 0.5 * (a + b);
            idx = (idx + 1) % size;
            let t = j as f64 / SR;
            let release = if t < 0.4 { 1.0 } else { exp(-(t - 0.4) / 0.09) };
            let attack = 1.0 - exp(-t / 0.001);
            self.l[s0 + j] += (a * gl * release * attack) as f32;
            self.r[s0 + j] += (a * gr * release * attack) as f32;
        }
    }

    /// A quiet click: a tiny tone and a soft low push.
    fn tick(&mut self, f: f64, t0: f64, amp: f64, pan: f64) {
        self.render(t0, amp, pan, 0.09, 0.06, |t, k| {
            let w = 2.0 * PI * f * k * t;
            0.7 * sin(w) * exp(-t / 0.0035)
                + 0.5 * sin(w / 8.0) * exp(-t / 0.012) * (1.0 - exp(-t / 0.001))
        });
    }

    fn sine(&mut self, f: f64, t0: f64, amp: f64, decay: f64) {
        self.render(t0, amp, 0.0, decay * 1.2 + 0.6, decay * 1.2, |t, k| {
            sin(2.0 * PI * f * k * t) * (1.0 - exp(-t / 0.004)) * exp(-t / decay)
        });
    }

    /// Room (simplified Freeverb: 4 combs + 2 all-passes per channel), a soft cut of the highs, a light
    /// warm saturation, silence trimmed at the end, a click-free fade, loudness up to `peak`.
    fn finish(&self, wet: f64, room: f64, peak: f32) -> Vec<u8> {
        let n = self.n();
        let (mut l, mut r) = (self.l.clone(), self.r.clone());
        let mono: Vec<f32> = (0..n).map(|i| (self.l[i] + self.r[i]) * 0.5).collect();
        let scale = SR / 44100.0;
        let combs = [1116, 1188, 1277, 1356].map(|d| (f64::from(d) * scale) as usize);
        let alls = [556, 441].map(|d| (f64::from(d) * scale) as usize);
        let spread = (23.0 * scale) as usize;
        let (fb, damp) = ((0.70 + 0.28 * room) as f32, 0.35f64 as f32);
        let tail = |shift: usize| {
            let mut y = vec![0f32; n];
            for d in combs.map(|d0| d0 + shift) {
                let (mut buf, mut idx, mut store) = (vec![0f32; d], 0, 0f32);
                for i in 0..n {
                    let out = buf[idx];
                    store = out * (1.0 - damp) + store * damp;
                    buf[idx] = mono[i] + store * fb;
                    idx = (idx + 1) % d;
                    y[i] += out;
                }
            }
            for d in alls.map(|d0| d0 + shift) {
                let (mut buf, mut idx) = (vec![0f32; d], 0);
                for yi in y.iter_mut() {
                    let bo = buf[idx];
                    buf[idx] = *yi + bo * 0.5;
                    *yi = bo - *yi;
                    idx = (idx + 1) % d;
                }
            }
            y
        };
        let rms =
            |a: &[f32]| (a.iter().fold(0f32, |s, v| s + v * v) / smax(1, a.len()) as f32).sqrt();
        let dry_rms = smax(rms(&l), rms(&r));
        let (tl, tr) = (tail(0), tail(spread));
        let g = dry_rms / smax(1e-9f64 as f32, smax(rms(&tl), rms(&tr))) * wet as f32;
        for i in 0..n {
            l[i] += tl[i] * g;
            r[i] += tr[i] * g;
        }
        // soft cut above ~9 kHz
        let a = (1.0 - exp(-2.0 * PI * 9000.0 / SR)) as f32;
        let (mut yl, mut yr) = (0f32, 0f32);
        for i in 0..n {
            yl += a * (l[i] - yl);
            l[i] = yl;
            yr += a * (r[i] - yr);
            r[i] = yr;
        }
        // warm saturation, then loudness up to peak
        let mut mx = 1e-9f64 as f32;
        for i in 0..n {
            mx = smax(smax(mx, l[i].abs()), r[i].abs());
        }
        let drive = 1.15f64 as f32;
        let norm = drive.tanh();
        let mut mx2 = 1e-9f64 as f32;
        for i in 0..n {
            l[i] = (drive * l[i] / mx).tanh() / norm;
            r[i] = (drive * r[i] / mx).tanh() / norm;
            mx2 = smax(smax(mx2, l[i].abs()), r[i].abs());
        }
        let k = peak / mx2;
        // trim the silence at the end (below −56 dB) and fade out the last 120 ms
        let quiet = 0.0016f64 as f32;
        let mut last = n - 1;
        while last > 0 && l[last].abs() * k < quiet && r[last].abs() * k < quiet {
            last -= 1;
        }
        let len = n.min(last + (0.01 * SR) as usize);
        let fade = len.min((0.12 * SR) as usize);
        let mut pcm = Vec::with_capacity(len * 4);
        for i in 0..len {
            let f: f32 = if i >= len - fade {
                (len - i) as f32 / fade as f32
            } else {
                1.0
            };
            for v in [l[i], r[i]] {
                let s = (smax(-1.0, smin(1.0, v * k * f)) * 32767.0) as i16;
                pcm.extend_from_slice(&s.to_le_bytes());
            }
        }
        let (bytes, rate) = (pcm.len() as u32, SR as u32);
        let mut d = Vec::with_capacity(44 + pcm.len());
        d.extend_from_slice(b"RIFF");
        d.extend_from_slice(&(36 + bytes).to_le_bytes());
        d.extend_from_slice(b"WAVEfmt ");
        d.extend_from_slice(&16u32.to_le_bytes());
        d.extend_from_slice(&1u16.to_le_bytes());
        d.extend_from_slice(&2u16.to_le_bytes());
        d.extend_from_slice(&rate.to_le_bytes());
        d.extend_from_slice(&(rate * 4).to_le_bytes());
        d.extend_from_slice(&4u16.to_le_bytes());
        d.extend_from_slice(&16u16.to_le_bytes());
        d.extend_from_slice(b"data");
        d.extend_from_slice(&bytes.to_le_bytes());
        d.extend_from_slice(&pcm);
        d
    }
}

/// Standard base64 with padding, as `Data.base64EncodedString()`.
fn base64(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for ch in data.chunks(3) {
        let b = [ch[0], *ch.get(1).unwrap_or(&0), *ch.get(2).unwrap_or(&0)];
        let v = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        for i in 0..4 {
            let c = if i <= ch.len() {
                ABC[(v >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            };
            out.push(c);
        }
    }
    out
}

/// Port of `soundWAVBase64` (`Sounds.swift:431`).
pub fn sound_wav_base64(set: String, cue: String) -> Result<String, String> {
    Ok(match (SoundSet::from_name(&set), Cue::from_name(&cue)) {
        (Some(s), Some(c)) => base64(&s.wav(c)),
        _ => String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(SoundSet::from_name("ticks"), Some(SoundSet::Ticks));
        assert_eq!(SoundSet::from_name("Ticks"), None);
        assert_eq!(Cue::from_name("cancel"), Some(Cue::Cancel));
        assert_eq!(sound_wav_base64("warm".into(), "x".into()).unwrap(), "");
    }

    #[test]
    fn base64_matches_rfc4648() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn wav_shape() {
        let d = SoundSet::Ticks.wav(Cue::Cancel);
        assert_eq!(&d[..4], b"RIFF");
        assert_eq!(&d[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes([d[24], d[25], d[26], d[27]]), 48000);
        assert_eq!(d.len() % 4, 0);
        assert_eq!(
            SoundSet::Off.wav(Cue::Start),
            SoundSet::Warm.wav(Cue::Start)
        );
    }
}
