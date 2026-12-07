//! Кольори й плавності — ті самі, що в Bar.swift (`Palette`, `glow`, `springEase`, `easeOut`).

/// Колір без прозорості, компоненти 0…1 (sRGB).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl Rgb {
    pub const fn new(r: f32, g: f32, b: f32) -> Rgb {
        Rgb { r, g, b }
    }

    /// Лінійне змішування: t = 0 — self, t = 1 — `o`.
    pub fn mix(self, o: Rgb, t: f32) -> Rgb {
        Rgb::new(
            self.r + (o.r - self.r) * t,
            self.g + (o.g - self.g) * t,
            self.b + (o.b - self.b) * t,
        )
    }

    /// Колір для tiny-skia з прозорістю `alpha` (0…1).
    pub fn alpha(self, alpha: f32) -> tiny_skia::Color {
        tiny_skia::Color::from_rgba(
            self.r.clamp(0.0, 1.0),
            self.g.clamp(0.0, 1.0),
            self.b.clamp(0.0, 1.0),
            alpha.clamp(0.0, 1.0),
        )
        .unwrap_or(tiny_skia::Color::TRANSPARENT)
    }
}

/// Палітра смужки (нейтральний графіт + бурштин).
pub mod colors {
    use super::Rgb;
    /// #FF9A3C — головний акцент
    pub const AMBER: Rgb = Rgb::new(1.000, 0.604, 0.235);
    /// #E8572A — жар, глибокий кінець
    pub const EMBER: Rgb = Rgb::new(0.910, 0.341, 0.165);
    /// #FFD9A8 — нитка розжарення, найсвітліше
    pub const FILAMENT: Rgb = Rgb::new(1.000, 0.851, 0.659);
    /// #EDEDF0 — текст
    pub const PAPER: Rgb = Rgb::new(0.929, 0.929, 0.941);
    /// #9A9AA2 — другорядний текст
    pub const ASH: Rgb = Rgb::new(0.604, 0.604, 0.635);
    /// #6A6A72 — неактивне
    pub const DIM: Rgb = Rgb::new(0.416, 0.416, 0.447);
    /// #141416 — тло, нейтральний графіт
    pub const SMOKE: Rgb = Rgb::new(0.078, 0.078, 0.086);
    /// #1B1B1E — панель списку
    pub const SMOKE2: Rgb = Rgb::new(0.106, 0.106, 0.118);
    /// #242428 — пульт програвача
    pub const DECK: Rgb = Rgb::new(0.141, 0.141, 0.157);
    /// #FF5D52 — помилка
    pub const SIGNAL: Rgb = Rgb::new(1.000, 0.365, 0.322);
}

/// Світло лампи: жар → бурштин → нитка (u ∈ 0…1).
pub fn glow(u: f64) -> Rgb {
    let u = clamp01(u) as f32;
    if u < 0.55 {
        colors::EMBER.mix(colors::AMBER, u / 0.55)
    } else {
        colors::AMBER.mix(colors::FILAMENT, (u - 0.55) / 0.45)
    }
}

pub fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

/// М'яка пружина з невеликим перельотом (~6 %): 0 → 1.
pub fn spring_ease(p: f64) -> f64 {
    let p = clamp01(p);
    if p >= 1.0 {
        1.0
    } else {
        1.0 - (-7.0 * p).exp() * (8.0 * p).cos()
    }
}

pub fn ease_out(p: f64) -> f64 {
    let q = 1.0 - clamp01(p);
    1.0 - q * q * q
}
