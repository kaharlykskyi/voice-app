//! Клавіші Voice на Windows (як KeyWatcher.swift на Mac):
//!   двічі «чисто» натиснути тригер (типово правий Alt; ще — лівий Ctrl чи лівий Shift) — почати запис;
//!   лівого Alt серед них немає: після нього вставка в деяких програмах не доходила;
//!   під час запису натиснути його один раз — зупинити;
//!   Esc під час запису — скасувати (Esc ковтаємо, щоб він не перервав, наприклад, Claude Code);
//!   Ctrl+Alt+V — вставити останнє, Ctrl+Alt+C — скопіювати останнє, Ctrl+Alt+H — історія.
//! Низькорівневий перехоплювач живе в окремому потоці зі своїм циклом повідомлень: хоч би чим був
//! зайнятий головний потік, клавіатура не гальмує. Там же стежимо, яка програма попереду (куди вставляти).
//!
//! Alt на Windows: одиночне натискання переводить фокус у меню програми (у браузері — на кнопку меню), і тоді
//! вставка Ctrl+V йде в меню, а не в поле. Тому «чисте» відпускання Alt ми ковтаємо й відтворюємо самі вже
//! після непризначеної клавіші (0xE8): програма бачить Alt + клавішу, а не самотній Alt (так робить AutoHotkey).
use crate::platform::KeyAction;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use voice_core::time::mono_now;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, GetWindowThreadProcessId, PostThreadMessageW, SetWindowsHookExW,
    TranslateMessage, WM_APP,
    EVENT_SYSTEM_FOREGROUND, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, MSG, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WINEVENT_OUTOFCONTEXT, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_RBUTTONDOWN, WM_XBUTTONDOWN,
};

/// Тап: клавішу відпущено не пізніше ніж за стільки після натискання.
const TAP_MAX_HOLD: f64 = 0.35;
/// Друге натискання — не пізніше ніж за стільки після першого відпускання.
const DOUBLE_TAP_GAP: f64 = 0.40;
/// Одразу після старту одинарний тап не зупиняє (щоб випадкове третє натискання не обірвало запис).
const STOP_GUARD: f64 = 0.35;

const VK_SHIFT_L: u32 = 0xA0;
const VK_SHIFT_R: u32 = 0xA1;
const VK_CTRL_L: u32 = 0xA2;
const VK_CTRL_R: u32 = 0xA3;
const VK_ALT_L: u32 = 0xA4;
const VK_ALT_R: u32 = 0xA5;
const VK_WIN_L: u32 = 0x5B;
const VK_WIN_R: u32 = 0x5C;
const VK_SHIFT: u32 = 0x10;
const VK_CONTROL: u32 = 0x11;
const VK_MENU: u32 = 0x12;
const VK_ESCAPE: u32 = 0x1B;
/// Непризначена клавіша — «маска», щоб відпущений Alt не відкривав меню.
const VK_MASK: u16 = 0xE8;
/// Фізичні клавіші (скан-коди) — працює на будь-якій розкладці.
const SC_V: u32 = 0x2F;
const SC_C: u32 = 0x2E;
const SC_H: u32 = 0x23;
/// Ctrl, який Windows підкидає разом з AltGr (правим Alt на деяких розкладках).
const SC_ALTGR_CTRL: u32 = 0x21D;

static TRIGGER: AtomicU8 = AtomicU8::new(2); // 0 — лівий Ctrl, 1 — лівий Shift, 2 — правий Alt
static RECORDING: AtomicBool = AtomicBool::new(false);
static RECORDING_SINCE: AtomicU64 = AtomicU64::new(0);
static INSTALLED: AtomicBool = AtomicBool::new(false);
/// Потік перехоплювача (туди просимо відтворити відпускання Alt — поза самою процедурою перехоплення).
static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
/// Повідомлення потоку: «маска + відпустити Alt»; wParam — код клавіші, lParam — скан-код.
const WM_RELEASE_ALT: u32 = WM_APP + 1;
/// Останнє вікно «справжньої» програми попереду (не Voice, не панель задач) — туди вставляти з панелі.
static LAST_APP: AtomicIsize = AtomicIsize::new(0);
static SINK: OnceLock<Box<dyn Fn(KeyAction) + Send + Sync>> = OnceLock::new();

#[derive(Default)]
struct Tap {
    down_at: Option<f64>,
    first_up_at: Option<f64>,
    /// які модифікатори зараз затиснуті (віртуальні коди лівих/правих)
    held: HashSet<u32>,
    /// відпускання яких клавіш проковтнути (бо проковтнули натискання)
    swallow_up: HashSet<u32>,
}

static TAP: Mutex<Option<Tap>> = Mutex::new(None);

pub fn set_trigger(id: &str) {
    TRIGGER.store(
        match id {
            "lctrl" => 0,
            "lshift" => 1,
            _ => 2, // "ropt" і все старе («opt», «rshift») — правий Alt
        },
        Ordering::Relaxed,
    );
}

pub fn set_recording(on: bool) {
    RECORDING.store(on, Ordering::Relaxed);
    RECORDING_SINCE.store(mono_now().to_bits(), Ordering::Relaxed);
}

pub fn installed() -> bool {
    INSTALLED.load(Ordering::Relaxed)
}

pub fn last_app_window() -> isize {
    LAST_APP.load(Ordering::Relaxed)
}

/// Ставить перехоплювачі в окремому потоці. `sink` викликається з того потоку — нехай лише передає подію далі.
pub fn install(sink: Box<dyn Fn(KeyAction) + Send + Sync>) -> bool {
    if installed() {
        return true;
    }
    let _ = SINK.set(sink);
    if let Ok(mut t) = TAP.lock() {
        *t = Some(Tap::default());
    }
    let (tx, rx) = std::sync::mpsc::channel::<bool>();
    let spawned = std::thread::Builder::new().name("voice.keys".into()).spawn(move || {
        // SAFETY: виклики Win32 з власного потоку; процедури перехоплення — extern "system" нижче, без стану поза
        // статичними змінними під м'ютексом; цикл повідомлень тримає перехоплювачі живими.
        unsafe {
            let hinst = GetModuleHandleW(None).ok();
            let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), hinst.map(|h| h.into()), 0);
            let _ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hinst.map(|h| h.into()), 0);
            let _fg = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(foreground_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            let ok = kb.is_ok();
            HOOK_THREAD.store(GetCurrentThreadId(), Ordering::Relaxed);
            INSTALLED.store(ok, Ordering::Relaxed);
            let _ = tx.send(ok);
            if !ok {
                return;
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.hwnd.0.is_null() && msg.message == WM_RELEASE_ALT {
                    release_alt(msg.wParam.0 as u16, msg.lParam.0 as u16);
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    });
    if spawned.is_err() {
        return false;
    }
    rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or(false)
}

fn fire(a: KeyAction) {
    if let Some(s) = SINK.get() {
        s(a);
    }
}

fn is_modifier(vk: u32) -> bool {
    matches!(vk, VK_SHIFT_L | VK_SHIFT_R | VK_CTRL_L | VK_CTRL_R | VK_ALT_L | VK_ALT_R | VK_WIN_L | VK_WIN_R | VK_SHIFT | VK_CONTROL | VK_MENU)
}

/// Які фізичні клавіші — тригер.
fn trigger_codes() -> &'static [u32] {
    match TRIGGER.load(Ordering::Relaxed) {
        0 => &[VK_CTRL_L],
        1 => &[VK_SHIFT_L],
        _ => &[VK_ALT_R],
    }
}

fn trigger_is_alt() -> bool {
    TRIGGER.load(Ordering::Relaxed) == 2
}

/// Підкинути «маску» між натисканням і відпусканням Alt, щоб меню програми не відкрилось.
fn send_mask() {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(VK_MASK), wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    };
    let inputs = [key(Default::default()), key(KEYEVENTF_KEYUP)];
    // SAFETY: масив INPUT правильно заповнений, розмір структури — її справжній розмір.
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Маска, а за нею — відпускання Alt, яке ми проковтнули (одним пакетом, щоб між ними нічого не вклинилось).
fn release_alt(vk: u16, scan: u16) {
    let key = |vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    };
    let ext = if vk as u32 == VK_ALT_R { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
    let inputs = [
        key(VK_MASK, 0, KEYBD_EVENT_FLAGS(0)),
        key(VK_MASK, 0, KEYEVENTF_KEYUP),
        key(vk, scan, KEYEVENTF_KEYUP | ext),
    ];
    // SAFETY: масив INPUT правильно заповнений, розмір структури — її справжній розмір.
    let n = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if n != 3 {
        voice_core::vlog!("Alt: не вдалося відтворити відпускання ({n}/3)");
    }
}

/// Попросити потік перехоплювача відтворити відпускання Alt (сама процедура перехоплення має повернутись швидко).
fn post_release_alt(vk: u32, scan: u32) -> bool {
    let t = HOOK_THREAD.load(Ordering::Relaxed);
    // SAFETY: повідомлення без вказівників — лише числа.
    t != 0 && unsafe { PostThreadMessageW(t, WM_RELEASE_ALT, WPARAM(vk as usize), LPARAM((scan & 0xFF) as isize)) }.is_ok()
}

/// true — подію проковтнути.
fn on_key(vk: u32, scan: u32, up: bool, injected: bool) -> bool {
    if injected || (vk == VK_CTRL_L && scan == SC_ALTGR_CTRL) {
        return false; // свої ж ⌃V і маска, і фальшивий Ctrl від AltGr
    }
    let Ok(mut g) = TAP.lock() else { return false };
    let Some(t) = g.as_mut() else { return false };
    let now = mono_now();
    if is_modifier(vk) {
        let repeat = !up && t.held.contains(&vk);
        if up {
            t.held.remove(&vk);
        } else {
            t.held.insert(vk);
        }
        if repeat {
            return false; // автоповтор затиснутої клавіші — не нова подія
        }
        let codes = trigger_codes();
        if !codes.contains(&vk) {
            t.down_at = None;
            t.first_up_at = None; // інший модифікатор — скидання
            return false;
        }
        // будь-який інший затиснутий модифікатор (чи другий бік того самого) — це не тап
        let others = t.held.iter().any(|&h| h != vk);
        if others {
            t.down_at = None;
            t.first_up_at = None;
            return false;
        }
        if !up {
            if t.down_at.is_some() {
                t.down_at = None;
                t.first_up_at = None;
                return false;
            }
            if t.first_up_at.is_some_and(|u| now - u > DOUBLE_TAP_GAP) {
                t.first_up_at = None;
            }
            t.down_at = Some(now);
            if trigger_is_alt() {
                send_mask();
            }
            return false;
        }
        let Some(d) = t.down_at.take() else {
            t.first_up_at = None;
            return false;
        };
        if now - d > TAP_MAX_HOLD {
            t.first_up_at = None;
            return false;
        }
        // «чистий» тап Alt: відпускання ковтаємо й відтворюємо після маски — меню програми не відкриється
        let swallow = trigger_is_alt() && post_release_alt(vk, scan);
        if RECORDING.load(Ordering::Relaxed) {
            t.first_up_at = None;
            let since = f64::from_bits(RECORDING_SINCE.load(Ordering::Relaxed));
            if now - since >= STOP_GUARD {
                fire(KeyAction::Stop);
            }
        } else if t.first_up_at.is_some_and(|u| now - u <= DOUBLE_TAP_GAP) {
            t.first_up_at = None;
            fire(KeyAction::Start);
        } else {
            t.first_up_at = Some(now);
        }
        return swallow;
    }
    // звичайна клавіша
    if up {
        return t.swallow_up.remove(&vk);
    }
    let repeated = t.swallow_up.contains(&vk);
    t.down_at = None;
    t.first_up_at = None; // натиснута звичайна клавіша — це не тап
    let held = |a: u32, b: u32| t.held.contains(&a) || t.held.contains(&b);
    let ctrl = held(VK_CTRL_L, VK_CTRL_R);
    let shift = held(VK_SHIFT_L, VK_SHIFT_R);
    let win = held(VK_WIN_L, VK_WIN_R);
    let lalt = t.held.contains(&VK_ALT_L);
    let ralt = t.held.contains(&VK_ALT_R);
    let none = !ctrl && !shift && !win && !lalt && !ralt;
    if vk == VK_ESCAPE && none && RECORDING.load(Ordering::Relaxed) {
        if !repeated {
            fire(KeyAction::Cancel);
        }
        t.swallow_up.insert(vk);
        return true;
    }
    if ctrl && lalt && !ralt && !shift && !win {
        let action = match scan {
            SC_V => Some(KeyAction::PasteLast),
            SC_C => Some(KeyAction::CopyLast),
            SC_H => Some(KeyAction::History),
            _ => None,
        };
        if let Some(a) = action {
            if !repeated {
                fire(a);
            }
            t.swallow_up.insert(vk);
            return true;
        }
    }
    false
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: для WH_KEYBOARD_LL lparam — вказівник на KBDLLHOOKSTRUCT, дійсний під час виклику.
        let k = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let up = k.flags.0 & LLKHF_UP.0 != 0;
        let injected = k.flags.0 & LLKHF_INJECTED.0 != 0;
        let scan = k.scanCode | if k.flags.0 & 1 != 0 { 0x100 } else { 0 };
        let swallow = std::panic::catch_unwind(|| on_key(k.vkCode, scan, up, injected)).unwrap_or(false);
        if swallow {
            return LRESULT(1);
        }
    }
    // SAFETY: передаємо подію далі за правилами Win32.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && matches!(wparam.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN) {
        // клацання мишею (наприклад, Shift+клік) — це не тап
        if let Ok(mut g) = TAP.lock() {
            if let Some(t) = g.as_mut() {
                t.down_at = None;
                t.first_up_at = None;
            }
        }
    }
    // SAFETY: передаємо подію далі за правилами Win32.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn foreground_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if hwnd.0.is_null() {
        return;
    }
    let mut pid = 0u32;
    // SAFETY: hwnd — дійсне вікно з події; pid — локальна змінна.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == GetCurrentProcessId() || super::is_shell_window(hwnd) {
            return;
        }
    }
    LAST_APP.store(hwnd.0 as isize, Ordering::Relaxed);
}
