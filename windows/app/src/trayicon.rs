//! Значок у треї: логотип Voice; під час запису — червона крапка, поки розпізнає — світла.
//! (На Mac у смужці меню: mic → mic.fill → waveform.)
use crate::model::Phase;

fn decode(png_bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let dec = png::Decoder::new(std::io::Cursor::new(png_bytes));
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width, info.height);
    let px = match info.color_type {
        png::ColorType::Rgba => buf[..(w * h * 4) as usize].to_vec(),
        png::ColorType::Rgb => buf[..(w * h * 3) as usize].chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        _ => return None,
    };
    Some((w, h, px))
}

/// Крапка-позначка в правому нижньому куті.
fn badge(px: &mut [u8], w: u32, h: u32, color: [u8; 3]) {
    let r = w as f32 * 0.22;
    let (cx, cy) = (w as f32 - r - 0.5, h as f32 - r - 0.5);
    for y in 0..h {
        for x in 0..w {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let i = ((y * w + x) * 4) as usize;
            let (fill, ring) = (r - d, r + w as f32 * 0.06 - d);
            if fill > -0.5 {
                let a = (fill + 0.5).clamp(0.0, 1.0);
                for k in 0..3 {
                    px[i + k] = (px[i + k] as f32 * (1.0 - a) + color[k] as f32 * a) as u8;
                }
                px[i + 3] = px[i + 3].max((a * 255.0) as u8);
            } else if ring > -0.5 {
                let a = (ring + 0.5).clamp(0.0, 1.0);
                for k in 0..3 {
                    px[i + k] = (px[i + k] as f32 * (1.0 - a) + 20.0 * a) as u8;
                }
                px[i + 3] = px[i + 3].max((a * 255.0) as u8);
            }
        }
    }
}

fn rgba(phase: Phase) -> (u32, u32, Vec<u8>) {
    let (w, h, mut px) = decode(include_bytes!("../assets/tray-32.png")).unwrap_or((1, 1, vec![0; 4]));
    match phase {
        Phase::Idle => {}
        Phase::Recording => badge(&mut px, w, h, [0xFF, 0x5D, 0x52]),
        Phase::Transcribing => badge(&mut px, w, h, [0xFF, 0xD9, 0xA8]),
    }
    (w, h, px)
}

pub fn icon(phase: Phase) -> tray_icon::Icon {
    let (w, h, px) = rgba(phase);
    tray_icon::Icon::from_rgba(px, w, h).unwrap_or_else(|_| tray_icon::Icon::from_rgba(vec![0; 4], 1, 1).expect("1x1"))
}

/// Значок для заголовків вікон.
pub fn window_icon() -> Option<winit::window::Icon> {
    let (w, h, px) = decode(include_bytes!("../assets/tray-64.png"))?;
    winit::window::Icon::from_rgba(px, w, h).ok()
}
