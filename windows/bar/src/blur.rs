//! Розмиття однієї маски (u8) трьома проходами «коробки» в кожен бік — майже гаусове, а час не залежить
//! від радіуса. tiny-skia розмиття не вміє, а смужці воно потрібне для тіні, сяйва й світіння ліній.

/// Ширини трьох коробок, що разом дають гаус із сигмою `sigma` (W. Jarosz / I. Kutskir).
fn boxes_for_gauss(sigma: f32) -> [usize; 3] {
    let n = 3.0f32;
    let w_ideal = (12.0 * sigma * sigma / n + 1.0).sqrt();
    let mut wl = w_ideal.floor() as i32;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wl = wl.max(1);
    let wu = wl + 2;
    let wlf = wl as f32;
    let m_ideal =
        (12.0 * sigma * sigma - n * wlf * wlf - 4.0 * n * wlf - 3.0 * n) / (-4.0 * wlf - 4.0);
    let m = m_ideal.round() as i32;
    let mut out = [0usize; 3];
    for (i, o) in out.iter_mut().enumerate() {
        *o = if (i as i32) < m {
            wl as usize
        } else {
            wu as usize
        };
    }
    out
}

/// Розмиває `data` (w×h, рядок за рядком) на місці; за краями — нулі. `tmp` — робочий буфер.
pub fn blur_mask(data: &mut [u8], w: usize, h: usize, sigma: f32, tmp: &mut Vec<u8>) {
    if sigma < 0.3 || w == 0 || h == 0 {
        return;
    }
    debug_assert_eq!(data.len(), w * h);
    tmp.clear();
    tmp.resize(w * h, 0);
    let mut sums: Vec<u32> = vec![0; w];
    for size in boxes_for_gauss(sigma) {
        let r = size / 2;
        if r == 0 {
            continue;
        }
        box_h(data, tmp, w, h, r);
        box_v(tmp, data, w, h, r, &mut sums);
    }
}

#[inline]
fn div(sum: u32, inv: u64) -> u8 {
    ((sum as u64 * inv + (1 << 23)) >> 24) as u8
}

/// Коробка по рядках: src → dst.
fn box_h(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let d = 2 * r + 1;
    let inv = (1u64 << 24) / d as u64;
    for y in 0..h {
        let s = &src[y * w..(y + 1) * w];
        let o = &mut dst[y * w..(y + 1) * w];
        // сума вікна [x - r, x + r]
        let mut sum: u32 = s[..r.min(w)].iter().map(|&v| v as u32).sum();
        for x in 0..w {
            if x + r < w {
                sum += s[x + r] as u32;
            }
            o[x] = div(sum, inv);
            if x >= r {
                sum -= s[x - r] as u32;
            }
        }
    }
}

/// Коробка по стовпчиках: src → dst, рядок за рядком (дружньо до кешу).
fn box_v(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, sums: &mut [u32]) {
    let d = 2 * r + 1;
    let inv = (1u64 << 24) / d as u64;
    sums.fill(0);
    for row in src.chunks_exact(w).take(r.min(h)) {
        for (s, &v) in sums.iter_mut().zip(row) {
            *s += v as u32;
        }
    }
    for y in 0..h {
        if y + r < h {
            let add = &src[(y + r) * w..(y + r + 1) * w];
            for (s, &v) in sums.iter_mut().zip(add) {
                *s += v as u32;
            }
        }
        let o = &mut dst[y * w..(y + 1) * w];
        for (o, &s) in o.iter_mut().zip(sums.iter()) {
            *o = div(s, inv);
        }
        if y >= r {
            let sub = &src[(y - r) * w..(y - r + 1) * w];
            for (s, &v) in sums.iter_mut().zip(sub) {
                *s -= v as u32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_mass_and_spreads() {
        let (w, h) = (64, 64);
        let mut m = vec![0u8; w * h];
        for y in 24..40 {
            for x in 24..40 {
                m[y * w + x] = 255;
            }
        }
        let before: u32 = m.iter().map(|&v| v as u32).sum();
        let mut tmp = Vec::new();
        blur_mask(&mut m, w, h, 4.0, &mut tmp);
        let after: u32 = m.iter().map(|&v| v as u32).sum();
        assert!((before as f32 - after as f32).abs() / (before as f32) < 0.03);
        assert!(m[32 * w + 32] > 200);
        assert!(m[32 * w + 20] > 10 && m[32 * w + 20] < 128);
        assert_eq!(m[0], 0);
    }

    #[test]
    fn boxes_match_sigma() {
        for sigma in [1.0f32, 2.5, 7.0, 14.0] {
            let b = boxes_for_gauss(sigma);
            // дисперсія коробки ширини d — (d² - 1) / 12
            let var: f32 = b.iter().map(|&d| ((d * d) as f32 - 1.0) / 12.0).sum();
            assert!((var.sqrt() - sigma).abs() < 0.5, "{sigma} {b:?}");
        }
    }
}
