//! WAV PCM 16 біт моно 16 кГц: заголовок, полагодити обірваний файл, тривалість, семпли.
pub const WAV_RATE: u32 = 16000;

/// Заголовок WAV (44 байти). Поки запис іде, розміри нульові — їх дописують у кінці.
pub fn wav_header(data_bytes: u32, rate: u32) -> [u8; 44] {
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + data_bytes).to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&1u16.to_le_bytes());
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&(rate * 2).to_le_bytes());
    h[32..34].copy_from_slice(&2u16.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    h
}

pub fn make_wav(samples: &[i16]) -> Vec<u8> {
    let mut d = Vec::with_capacity(44 + samples.len() * 2);
    d.extend_from_slice(&wav_header((samples.len() * 2) as u32, WAV_RATE));
    for s in samples {
        d.extend_from_slice(&s.to_le_bytes());
    }
    d
}

/// Файл, обірваний посеред запису (програма впала чи її вбили): розміри в заголовку беремо з довжини файлу.
/// Повертає секунди звуку.
pub fn repair_wav(path: &std::path::Path) -> Option<f64> {
    use std::io::{Seek, SeekFrom, Write};
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(path).ok()?;
    let end = f.seek(SeekFrom::End(0)).ok()?;
    if end < 44 {
        return None;
    }
    let data_bytes = ((end - 44) & !1) as u32;
    f.seek(SeekFrom::Start(4)).ok()?;
    f.write_all(&(36 + data_bytes).to_le_bytes()).ok()?;
    f.seek(SeekFrom::Start(40)).ok()?;
    f.write_all(&data_bytes.to_le_bytes()).ok()?;
    Some(data_bytes as f64 / (WAV_RATE * 2) as f64)
}

/// Тривалість WAV за заголовком (fmt → byteRate, data → розмір).
pub fn wav_seconds(d: &[u8]) -> Option<f64> {
    let (rate, data) = chunks(d)?;
    Some(data.len() as f64 / rate as f64)
}

/// Семпли 16-бітного WAV (моно; якщо каналів більше — береться все підряд, як є).
pub fn wav_samples(d: &[u8]) -> Option<Vec<i16>> {
    let (_, data) = chunks(d)?;
    Some(data.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect())
}

fn chunks(d: &[u8]) -> Option<(u32, &[u8])> {
    if d.len() < 12 || &d[0..4] != b"RIFF" || &d[8..12] != b"WAVE" {
        return None;
    }
    let u32at = |o: usize| u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]);
    let mut o = 12;
    let mut byte_rate = 0;
    while o + 8 <= d.len() {
        let id = &d[o..o + 4];
        let size = u32at(o + 4) as usize;
        if id == b"fmt " && o + 20 <= d.len() {
            byte_rate = u32at(o + 16);
        }
        if id == b"data" {
            if byte_rate == 0 {
                return None;
            }
            let end = (o + 8 + size).min(d.len());
            return Some((byte_rate, &d[o + 8..end]));
        }
        o += 8 + size + (size & 1);
    }
    None
}
