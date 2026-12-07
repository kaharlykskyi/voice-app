//! Те, що залежить від системи: клавіші, вставка, буфер обміну, смужка поверх усього, автозапуск, значки програм.
//! На Windows — справжнє; деінде (розробка на Mac) — заглушки, щоб інтерфейс можна було запускати й перевіряти.
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use self::other::*;

/// Що зробили клавішами (з потоку перехоплювача).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Start,
    Stop,
    Cancel,
    PasteLast,
    CopyLast,
    History,
}

/// Робоча область монітора (без панелі задач) у фізичних пікселях і його масштаб (1.0 = 96 dpi).
#[derive(Clone, Copy, Debug)]
pub struct WorkArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub scale: f32,
}
