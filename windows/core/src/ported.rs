//! Перевірені частини: перенесені зі Swift через rust-anything і звірені з оригіналом на тисячах записаних
//! випадків (`rust-anything gate` у ../../rust/<одиниця>). Підключаються як є — той самий файл, що пройшов перевірку.
#![allow(dead_code)]

#[path = "../../../rust/support-rs/src/port.rs"]
pub mod support;

#[path = "../../../rust/dictation-rs/src/port.rs"]
pub mod dictation;

#[path = "../../../rust/silence-rs/src/port.rs"]
pub mod silence;

#[path = "../../../rust/spectrum-rs/src/port.rs"]
pub mod spectrum;

#[path = "../../../rust/vocabulary-rs/src/port.rs"]
pub mod vocabulary;

#[path = "../../../rust/sounds-rs/src/port.rs"]
pub mod sounds;

#[path = "../../../rust/usage-rs/src/port.rs"]
pub mod usage;
