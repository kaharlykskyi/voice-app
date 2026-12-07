//! Заглушки для розробки не на Windows: інтерфейс і звук працюють, а клавіші, вставка й смужка — ні.
use super::{KeyAction, WorkArea};

pub fn install_keys(_sink: Box<dyn Fn(KeyAction) + Send + Sync>) -> bool {
    true
}
pub fn keys_installed() -> bool {
    true
}
pub fn set_recording(_on: bool) {}
pub fn set_trigger(_id: &str) {}

pub fn single_instance() -> bool {
    true
}

fn open(arg: &str) {
    let _ = std::process::Command::new("open").arg(arg).spawn();
}
pub fn open_url(url: &str) {
    open(url);
}
pub fn open_path(path: &str) {
    open(path);
}
pub fn reveal(path: &str) {
    let _ = std::process::Command::new("open").args(["-R", path]).spawn();
}
pub fn open_mic_settings() {}
pub fn mic_allowed() -> bool {
    true
}
pub fn launch_at_login() -> bool {
    false
}
pub fn set_launch_at_login(_on: bool) -> Result<(), String> {
    Ok(())
}

pub fn frontmost_app() -> Option<(String, String)> {
    None
}
pub fn frontmost_is_self() -> bool {
    false
}
pub fn restore_last_app() -> bool {
    false
}
pub fn modifiers_held() -> bool {
    false
}
pub fn send_paste() {}

pub struct ClipSnapshot;
pub fn clipboard_seq() -> u32 {
    0
}
pub fn clipboard_snapshot() -> ClipSnapshot {
    ClipSnapshot
}
pub fn clipboard_set_text(text: &str) -> u32 {
    copy_text(text);
    0
}
pub fn clipboard_restore(_s: ClipSnapshot, _if_seq: u32) {}
pub fn copy_text(text: &str) {
    use std::io::Write;
    if let Ok(mut c) = std::process::Command::new("pbcopy").stdin(std::process::Stdio::piped()).spawn() {
        if let Some(i) = c.stdin.as_mut() {
            let _ = i.write_all(text.as_bytes());
        }
        let _ = c.wait();
    }
}
pub fn clipboard_text() -> Option<String> {
    let o = std::process::Command::new("pbpaste").output().ok()?;
    Some(String::from_utf8_lossy(&o.stdout).into_owned())
}

/// Значок програми з її .exe: (ширина, висота, RGBA).
pub fn exe_icon_rgba(_path: &str) -> Option<(usize, usize, Vec<u8>)> {
    None
}

pub fn bar_area() -> WorkArea {
    WorkArea { left: 0, top: 0, right: 1440, bottom: 900, scale: 2.0 }
}

pub fn work_area_at(_x: i32, _y: i32) -> WorkArea {
    bar_area()
}

pub struct Overlay;
impl Overlay {
    pub fn new() -> Option<Overlay> {
        None
    }
    pub fn show(&mut self, _x: i32, _y: i32, _w: u32, _h: u32, _rgba: &[u8]) {}
    pub fn hide(&mut self) {}
    pub fn visible(&self) -> bool {
        false
    }
}

/// Системний звук (0 старт, 1 стоп, 2 помилка, 3 скасування).
pub fn play_system_sound(_cue: u8) {}

/// Видалити все (на розробницькій машині — лише теку даних Voice-dev).
pub fn uninstall() {
    let _ = std::fs::remove_dir_all(voice_core::paths::data_dir());
}

/// Вигляд вікна панелі (на Windows — заокруглені кути й тонка рамка, як у системних панелей).
pub fn style_popup(_w: &winit::window::Window) {}

/// Встановлювач оновлення є лише для Windows: тут лише запис у журнал (а оновлення — «не вдалося»).
pub fn run_installer(path: &std::path::Path) -> std::io::Result<()> {
    voice_core::vlog!("оновлення: тут не Windows, встановлювач {} не запускаю", path.display());
    Err(std::io::ErrorKind::Unsupported.into())
}
