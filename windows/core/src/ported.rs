//! Перевірені частини: перенесені зі Swift через rust-anything і звірені з оригіналом на тисячах записаних
//! випадків (`rust-anything gate` у ../../shared/ported/<одиниця>). Підключаються як є — той самий файл, що пройшов перевірку.
#![allow(dead_code)]

#[path = "../../../shared/ported/support-rs/src/port.rs"]
pub mod support;

#[path = "../../../shared/ported/dictation-rs/src/port.rs"]
pub mod dictation;

#[path = "../../../shared/ported/silence-rs/src/port.rs"]
pub mod silence;

#[path = "../../../shared/ported/spectrum-rs/src/port.rs"]
pub mod spectrum;

#[path = "../../../shared/ported/vocabulary-rs/src/port.rs"]
pub mod vocabulary;

#[path = "../../../shared/ported/sounds-rs/src/port.rs"]
pub mod sounds;

#[path = "../../../shared/ported/usage-rs/src/port.rs"]
pub mod usage;
