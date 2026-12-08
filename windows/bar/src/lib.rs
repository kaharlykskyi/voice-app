//! Смужка запису Voice (порт Bar.swift): стан і анімація ([`BarModel`]) та малювання кадру ([`render`],
//! [`BarRenderer`]) у tiny-skia Pixmap — RGBA premultiplied, прозоре поза капсулою й тінню. Від системи не
//! залежить: вікно (на Windows — layered window) лише показує готові кадри.
//!
//! ```no_run
//! use voice_bar::{BarModel, BarRenderer, BarState, BarStyle, PANEL_SIZE};
//! let mut m = BarModel::new();            // системні шрифти; свої — BarModel::with_fonts
//! m.style = BarStyle::Spectrum;
//! let now = 0.0;                          // монотонний час програми, с
//! m.begin_recording(now);
//! m.show(BarState::Recording, now, false);
//! m.level(0.6, now, Some(&[0.5; voice_bar::BANDS]));   // ~кожні 20 мс: гучність і 28 смуг
//! let mut r = BarRenderer::new();
//! let scale = 2.0;                        // пікселів на pt (DPI / 96 на Windows)
//! let frame = r.render(&m, now + 0.1, (PANEL_SIZE.0 * scale) as u32, (PANEL_SIZE.1 * scale) as u32, scale);
//! # let _ = frame;
//! ```
pub mod blur;
pub mod icons;
pub mod model;
pub mod palette;
pub mod render;
pub mod sample;
pub mod text;

pub use model::{
    BarModel, BarPlace, BarState, BarStyle, BarTint, LevelHistory, Look, SpectrumTape, BANDS, CAPSULE_BOTTOM,
    CAPSULE_H, CAPSULE_SIDE, DONE_TITLE, PANEL_SIZE, TEXT_SIZE, TIMER_SIZE, TRANSCRIBING_TITLE,
};
pub use palette::{colors, Rgb};
pub use render::{clock, default_center, place_center, render, BarRenderer};
pub use text::{Face, Fonts, InvalidFont, Weight};
pub use tiny_skia;
