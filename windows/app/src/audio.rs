//! Звук: запис мікрофона (16 кГц моно 16 біт, на диск уже під час запису), прослуховування записів з історії
//! і звуки старту/стопу. Те саме, що Recorder.swift / Playback / Sounds.swift.
//!
//! Запис: cpal (на Windows — WASAPI) дає звук у рідній частоті пристрою (зазвичай 48 кГц, кілька каналів);
//! тут він зводиться в моно, проходить фільтр нижніх частот і перераховується в 16 кГц.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::io::{Seek, SeekFrom, Write};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use voice_core::wav::{wav_header, WAV_RATE};

/// Рівень шматка: RMS 0…1, момент (mono_now), спектр (смуги 0…1). ~47 разів на секунду.
pub type LevelSink = Box<dyn Fn(f32, f64, Vec<f32>) + Send + Sync>;
/// Куди ще віддавати звук під час запису (потік на сервер): байти PCM 16 біт LE.
pub type ChunkSink = Box<dyn Fn(&[u8]) + Send>;
/// Спектр шматка 16-кГц семплів (смуги 0…1).
pub type Analyzer = Box<dyn FnMut(&[i16]) -> Vec<f32> + Send>;

#[derive(Debug)]
pub enum RecorderError {
    NoInput,
    Format(String),
    File(String),
    Start(String),
}

impl std::fmt::Display for RecorderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecorderError::NoInput => write!(f, "немає вхідного аудіопристрою"),
            RecorderError::Format(s) => write!(f, "формат мікрофона: {s}"),
            RecorderError::File(p) => write!(f, "не можу створити файл {p}"),
            RecorderError::Start(s) => write!(f, "мікрофон не стартував: {s}"),
        }
    }
}

/// Скільки 16-кГц семплів у шматку для рівня й спектра (≈21 мс, як 1024 семпли при 48 кГц на Mac).
const CHUNK: usize = 341;

/// Перерахунок у 16 кГц: фільтр нижніх частот (вікно Блекмана) + лінійна інтерполяція, стан між викликами.
struct Resampler {
    taps: Vec<f32>,
    hist: Vec<f32>,
    filtered: Vec<f32>,
    pos: f64,
    step: f64,
}

impl Resampler {
    fn new(in_rate: u32) -> Resampler {
        let step = in_rate as f64 / WAV_RATE as f64;
        let n = if in_rate <= WAV_RATE { 1 } else { 63 };
        let fc = 0.45 * WAV_RATE as f64 / in_rate as f64; // частка від частоти входу
        let mut taps: Vec<f32> = (0..n)
            .map(|i| {
                if n == 1 {
                    return 1.0;
                }
                let m = i as f64 - (n - 1) as f64 / 2.0;
                let sinc = if m == 0.0 { 2.0 * fc } else { (2.0 * std::f64::consts::PI * fc * m).sin() / (std::f64::consts::PI * m) };
                let w = 0.42 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / (n - 1) as f64).cos()
                    + 0.08 * (4.0 * std::f64::consts::PI * i as f64 / (n - 1) as f64).cos();
                (sinc * w) as f32
            })
            .collect();
        let sum: f32 = taps.iter().sum();
        if sum != 0.0 {
            taps.iter_mut().for_each(|t| *t /= sum);
        }
        Resampler { hist: vec![0.0; taps.len()], taps, filtered: Vec::new(), pos: 0.0, step }
    }

    /// Моно-семпли входу → 16-кГц семпли (дописуються в `out`).
    fn push(&mut self, input: &[f32], out: &mut Vec<i16>) {
        let n = self.taps.len();
        for &x in input {
            self.hist.rotate_left(1);
            self.hist[n - 1] = x;
            let y: f32 = self.hist.iter().zip(&self.taps).map(|(a, b)| a * b).sum();
            self.filtered.push(y);
        }
        while self.pos + 1.0 < self.filtered.len() as f64 {
            let i = self.pos.floor() as usize;
            let f = (self.pos - i as f64) as f32;
            let v = self.filtered[i] * (1.0 - f) + self.filtered[i + 1] * f;
            out.push((v.clamp(-1.0, 1.0) * 32767.0).round() as i16);
            self.pos += self.step;
        }
        let used = (self.pos.floor() as usize).min(self.filtered.len());
        self.filtered.drain(..used);
        self.pos -= used as f64;
    }
}

struct Shared {
    samples: Vec<i16>,
    pending: Vec<i16>,
    chunk_sink: Option<ChunkSink>,
}

pub struct Recorder {
    stream: Option<cpal::Stream>,
    shared: Arc<Mutex<Shared>>,
    writer: Option<(Sender<Vec<u8>>, std::thread::JoinHandle<()>)>,
    pub on_level: Option<Arc<LevelSink>>,
    pub analyzer: Arc<Mutex<Option<Analyzer>>>,
}

impl Default for Recorder {
    fn default() -> Self {
        Recorder {
            stream: None,
            shared: Arc::new(Mutex::new(Shared { samples: Vec::new(), pending: Vec::new(), chunk_sink: None })),
            writer: None,
            on_level: None,
            analyzer: Arc::new(Mutex::new(None)),
        }
    }
}

impl Recorder {
    /// Куди ще віддавати звук під час запису. Ставиться до `start`, знімається в `stop`.
    pub fn set_chunk_sink(&self, sink: Option<ChunkSink>) {
        if let Ok(mut s) = self.shared.lock() {
            s.chunk_sink = sink;
        }
    }

    pub fn start(&mut self, path: &std::path::Path) -> Result<(), RecorderError> {
        let host = cpal::default_host();
        let dev = host.default_input_device().ok_or(RecorderError::NoInput)?;
        let cfg = dev.default_input_config().map_err(|e| RecorderError::Format(e.to_string()))?;
        let rate = cfg.sample_rate();
        let channels = cfg.channels() as usize;
        if rate == 0 || channels == 0 {
            return Err(RecorderError::NoInput);
        }
        // файл: заголовок з нульовими розмірами, далі звук — у потоці запису
        let mut file = std::fs::File::create(path).map_err(|_| RecorderError::File(path.display().to_string()))?;
        file.write_all(&wav_header(0, WAV_RATE)).map_err(|_| RecorderError::File(path.display().to_string()))?;
        let (tx, rx) = channel::<Vec<u8>>();
        let handle = std::thread::Builder::new()
            .name("voice.rec.io".into())
            .spawn(move || {
                let mut written: u32 = 0;
                for d in rx {
                    if file.write_all(&d).is_ok() {
                        written += d.len() as u32;
                    }
                }
                // кінець: дописати розміри в заголовок
                let _ = file.seek(SeekFrom::Start(4)).and_then(|_| file.write_all(&(36 + written).to_le_bytes()));
                let _ = file.seek(SeekFrom::Start(40)).and_then(|_| file.write_all(&written.to_le_bytes()));
                let _ = file.flush();
            })
            .map_err(|e| RecorderError::Start(e.to_string()))?;
        if let Ok(mut s) = self.shared.lock() {
            s.samples = Vec::with_capacity(WAV_RATE as usize * 120);
            s.pending.clear();
        }
        let shared = self.shared.clone();
        let level = self.on_level.clone();
        let analyzer = self.analyzer.clone();
        let io = tx.clone();
        let mut rs = Resampler::new(rate);
        let mut mono: Vec<f32> = Vec::new();
        let mut out: Vec<i16> = Vec::new();
        let mut consume = move |data: &[f32]| {
            mono.clear();
            for frame in data.chunks(channels) {
                mono.push(frame.iter().sum::<f32>() / channels as f32);
            }
            out.clear();
            rs.push(&mono, &mut out);
            if out.is_empty() {
                return;
            }
            let bytes: Vec<u8> = out.iter().flat_map(|s| s.to_le_bytes()).collect();
            let mut chunks: Vec<Vec<i16>> = Vec::new();
            if let Ok(mut s) = shared.lock() {
                s.samples.extend_from_slice(&out);
                if let Some(sink) = &s.chunk_sink {
                    sink(&bytes);
                }
                s.pending.extend_from_slice(&out);
                while s.pending.len() >= CHUNK {
                    chunks.push(s.pending.drain(..CHUNK).collect());
                }
            }
            let _ = io.send(bytes);
            for c in chunks {
                let sum: f64 = c.iter().map(|&v| (v as f64) * (v as f64)).sum();
                let rms = ((sum / c.len() as f64).sqrt() / 32768.0) as f32;
                let bands = analyzer.lock().ok().and_then(|mut a| a.as_mut().map(|f| f(&c))).unwrap_or_default();
                if let Some(l) = &level {
                    l(rms, voice_core::time::mono_now(), bands);
                }
            }
        };
        let err = |e: cpal::Error| voice_core::vlog!("мікрофон: {e}");
        let sc = cfg.config();
        let stream = match cfg.sample_format() {
            cpal::SampleFormat::F32 => dev.build_input_stream::<f32, _, _>(sc, move |d, _| consume(d), err, None),
            cpal::SampleFormat::I16 => {
                let mut buf: Vec<f32> = Vec::new();
                dev.build_input_stream::<i16, _, _>(
                    sc,
                    move |d, _| {
                        buf.clear();
                        buf.extend(d.iter().map(|&v| v as f32 / 32768.0));
                        consume(&buf)
                    },
                    err,
                    None,
                )
            }
            cpal::SampleFormat::I32 => {
                let mut buf: Vec<f32> = Vec::new();
                dev.build_input_stream::<i32, _, _>(
                    sc,
                    move |d, _| {
                        buf.clear();
                        buf.extend(d.iter().map(|&v| v as f32 / 2147483648.0));
                        consume(&buf)
                    },
                    err,
                    None,
                )
            }
            other => return Err(RecorderError::Format(format!("{other:?}"))),
        }
        .map_err(|e| RecorderError::Start(e.to_string()))?;
        stream.play().map_err(|e| RecorderError::Start(e.to_string()))?;
        self.stream = Some(stream);
        self.writer = Some((tx, handle));
        Ok(())
    }

    /// Зупиняє запис, закриває файл з правильним заголовком і віддає семпли.
    pub fn stop(&mut self) -> Vec<i16> {
        self.stream = None; // зупиняє потік cpal
        if let Some((tx, h)) = self.writer.take() {
            drop(tx);
            let _ = h.join();
        }
        let Ok(mut s) = self.shared.lock() else { return Vec::new() };
        s.chunk_sink = None;
        s.pending.clear();
        std::mem::take(&mut s.samples)
    }
}

// MARK: - Відтворення

/// Спільний вихід звуку (відкривається при першій потребі).
fn sink() -> Option<&'static rodio::MixerDeviceSink> {
    static S: std::sync::OnceLock<Option<rodio::MixerDeviceSink>> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        let mut s = rodio::DeviceSinkBuilder::open_default_sink().ok()?;
        s.log_on_drop(false);
        Some(s)
    })
    .as_ref()
}

fn buffer(channels: u16, rate: u32, data: Vec<f32>) -> Option<rodio::buffer::SamplesBuffer> {
    Some(rodio::buffer::SamplesBuffer::new(
        std::num::NonZeroU16::new(channels)?,
        std::num::NonZeroU32::new(rate)?,
        data,
    ))
}

/// Прослуховування диктовки з історії: грати з будь-якого місця, перемотувати, знати, де зараз.
#[derive(Default)]
pub struct Playback {
    player: Option<rodio::Player>,
    duration: f64,
    pub path: Option<String>,
}

impl Playback {
    pub fn play(&mut self, path: &str, from: f64) -> bool {
        self.stop();
        let Some(data) = std::fs::read(path).ok() else { return false };
        let Some(samples) = voice_core::wav::wav_samples(&data) else { return false };
        let n = samples.len();
        let f: Vec<f32> = samples.iter().map(|&v| v as f32 / 32768.0).collect();
        let (Some(out), Some(buf)) = (sink(), buffer(1, WAV_RATE, f)) else { return false };
        let p = rodio::Player::connect_new(out.mixer());
        p.append(buf);
        self.duration = n as f64 / WAV_RATE as f64;
        if from > 0.0 {
            let _ = p.try_seek(std::time::Duration::from_secs_f64(from.clamp(0.0, 1.0) * self.duration));
        }
        p.play();
        self.player = Some(p);
        self.path = Some(path.to_string());
        true
    }

    pub fn seek(&mut self, fraction: f64) {
        if let Some(p) = &self.player {
            let _ = p.try_seek(std::time::Duration::from_secs_f64(fraction.clamp(0.0, 1.0) * self.duration));
        }
    }

    pub fn stop(&mut self) {
        if let Some(p) = self.player.take() {
            p.stop();
        }
        self.path = None;
    }

    /// Чи ще грає (false — дограло до кінця або зупинено).
    pub fn playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| !p.empty())
    }
    pub fn position(&self) -> f64 {
        self.player.as_ref().map(|p| p.get_pos().as_secs_f64()).unwrap_or(0.0)
    }
    pub fn progress(&self) -> f64 {
        if self.duration > 0.0 {
            (self.position() / self.duration).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// Готовий звук: стерео-семпли f32 і частота.
#[derive(Clone)]
pub struct Clip {
    pub rate: u32,
    pub channels: u16,
    pub data: Arc<Vec<f32>>,
}

impl Clip {
    pub fn seconds(&self) -> f64 {
        self.data.len() as f64 / self.channels.max(1) as f64 / self.rate.max(1) as f64
    }
}

/// Звуки старту/стопу/помилки/скасування: свіжий програвач на кожен звук (як AVAudioPlayer на Mac).
#[derive(Default)]
pub struct CuePlayer {
    current: Option<rodio::Player>,
    audition: Option<rodio::Player>,
}

impl CuePlayer {
    pub fn play(&mut self, clip: &Clip, volume: f32) {
        self.current = Self::start(clip, volume);
    }
    /// Для вікна «Звуки»: попередній пробний звук обривається.
    pub fn audition(&mut self, clip: &Clip, volume: f32) {
        if let Some(p) = self.audition.take() {
            p.stop();
        }
        self.audition = Self::start(clip, volume);
    }
    fn start(clip: &Clip, volume: f32) -> Option<rodio::Player> {
        let out = sink()?;
        let buf = buffer(clip.channels, clip.rate, clip.data.as_ref().clone())?;
        let p = rodio::Player::connect_new(out.mixer());
        p.set_volume(volume);
        p.append(buf);
        p.play();
        Some(p)
    }
}
