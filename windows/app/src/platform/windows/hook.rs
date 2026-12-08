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
//!
//! Які модифікатори затиснуті, ми рахуємо самі, але звіряємо з Windows (GetAsyncKeyState): перехоплювач бачить
//! не кожне відпускання (попереду вікно від адміністратора, як-от Диспетчер завдань; Win+L; Ctrl+Alt+Del; чужий
//! перехоплювач), і без звірки Alt «залипав» назавжди: Ctrl+C ставало Ctrl+Alt+C, а тап тригера не зараховувався.
//! Свої натискання (маска, відпускання Alt, Ctrl+V) позначаємо OWN_INPUT і пропускаємо; натискання інших програм
//! (перепризначення клавіш, віддалений доступ) рахуємо як звичайні.
use crate::platform::KeyAction;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use voice_core::time::mono_now;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId, OpenProcess, OpenProcessToken, SetThreadPriority,
    PROCESS_QUERY_LIMITED_INFORMATION, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, LASTINPUTINFO, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, PostThreadMessageW,
    SetTimer,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HOOKPROC, WINDOWS_HOOK_ID, WM_APP, WM_TIMER,
    EVENT_SYSTEM_FOREGROUND, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, MSG, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WINEVENT_OUTOFCONTEXT, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_RBUTTONDOWN, WM_XBUTTONDOWN,
};

/// Тап: клавішу відпущено не пізніше ніж за стільки після натискання.
const TAP_MAX_HOLD: f64 = 0.35;
/// Друге натискання — не пізніше ніж за стільки після першого відпускання.
const DOUBLE_TAP_GAP: f64 = 0.40;
/// Одразу після старту одинарний тап не зупиняє (щоб випадкове третє натискання не обірвало запис).
const STOP_GUARD: f64 = 0.35;
/// Автоповтор затиснутої клавіші приходить не рідше (найдовша затримка першого повтору у Windows — 1 с).
const SWALLOW_REPEAT_MAX: f64 = 1.5;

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
/// Повідомлення потоку: «модифікатор залип, скинули» — записати в журнал (не з самої процедури перехоплення).
const WM_STALE_KEY: u32 = WM_APP + 2;
/// Повідомлення потоку: «підкинути маску» (SendInput — не з самої процедури перехоплення).
const WM_SEND_MASK: u32 = WM_APP + 3;
/// Як часто перевіряти, чи Windows не зняла перехоплювачі (мс).
const WATCHDOG_MS: u32 = 3000;
/// Windows отримала введення, якого перехоплювачі не бачили довше за стільки (мс): привід перевірити пробою.
/// Живий перехоплювач бачить кожну подію за мілісекунди, тож пів секунди — із запасом.
const UNSEEN_MS: i32 = 500;
/// Проба показала, що перехоплювач живий (введення просто з'їв хтось інший), — стільки не перевіряти знову (мс).
const PROBE_QUIET_MS: u32 = 30_000;
/// Коли перехоплювач бачив останню подію (GetTickCount, мс).
static LAST_SEEN: AtomicU32 = AtomicU32::new(0);
/// Позначка (dwExtraInfo) проби: непризначена клавіша, яку бачить і ковтає лише наш перехоплювач.
const OWN_PROBE: usize = 0x564F_4950; // «VOIP»
/// Перехоплювач клавіатури отримав пробу.
static PROBE_SEEN: AtomicBool = AtomicBool::new(false);
/// Коли востаннє писали в журнал, що перехоплювачі поставлено знову.
static REHOOK_LOGGED_AT: AtomicU64 = AtomicU64::new(0);
/// Позначка (dwExtraInfo) натискань, які підкидає сам Voice: їх перехоплювач пропускає.
pub(super) const OWN_INPUT: usize = 0x564F_4943; // «VOIC»
/// Коли востаннє писали в журнал про залиплу клавішу (щоб не засмічувати його).
static STALE_LOGGED_AT: AtomicU64 = AtomicU64::new(0);
/// Останнє вікно «справжньої» програми попереду (не Voice, не панель задач) — туди вставляти з панелі.
static LAST_APP: AtomicIsize = AtomicIsize::new(0);
static SINK: OnceLock<Box<dyn Fn(KeyAction) + Send + Sync>> = OnceLock::new();

#[derive(Default)]
struct Tap {
    down_at: Option<f64>,
    first_up_at: Option<f64>,
    /// які модифікатори зараз затиснуті (віртуальні коди лівих/правих)
    held: HashSet<u32>,
    /// відпускання яких клавіш проковтнути (бо проковтнули натискання) і коли проковтнули останнє натискання
    swallow_up: HashMap<u32, f64>,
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
///
/// Windows мовчки знімає низькорівневий перехоплювач, якщо той хоч раз не відповів вчасно (наприклад, коли пам'яті
/// мало й потік чекав на диск), і клавіші просто перестають працювати. Тому кожні 3 с потік звіряє: якщо Windows
/// отримала введення, якого наші перехоплювачі не бачили, а попереду звичайне вікно (не від адміністратора, не екран
/// блокування), підкидаємо пробу. Не дійшла — перехоплювач мертвий, ставимо знову. Дійшла — введення з'їв хтось
/// інший (віртуальна машина, віддалений робочий стіл), і ми не лізем поперед нього в ланцюжку перехоплювачів.
pub fn install(sink: Box<dyn Fn(KeyAction) + Send + Sync>) -> bool {
    if installed() {
        return true;
    }
    let _ = SINK.set(sink);
    *TAP.lock().unwrap_or_else(PoisonError::into_inner) = Some(Tap::default());
    let (tx, rx) = std::sync::mpsc::channel::<bool>();
    let spawned = std::thread::Builder::new().name("voice.keys".into()).spawn(move || {
        // SAFETY: виклики Win32 з власного потоку; процедури перехоплення — extern "system" нижче, без стану поза
        // статичними змінними під м'ютексом; цикл повідомлень тримає перехоплювачі живими.
        unsafe {
            // потік робить мізерну роботу, але мусить відповідати вчасно, інакше Windows зніме перехоплювач
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            let hinst = GetModuleHandleW(None).ok();
            let set = |id: WINDOWS_HOOK_ID, proc: HOOKPROC| SetWindowsHookExW(id, proc, hinst.map(|h| h.into()), 0).ok();
            let mut kb = set(WH_KEYBOARD_LL, Some(keyboard_proc));
            let mut ms = set(WH_MOUSE_LL, Some(mouse_proc));
            let _fg = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(foreground_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            let ok = kb.is_some();
            LAST_SEEN.store(GetTickCount(), Ordering::Relaxed);
            HOOK_THREAD.store(GetCurrentThreadId(), Ordering::Relaxed);
            INSTALLED.store(ok, Ordering::Relaxed);
            let _ = tx.send(ok);
            if !ok {
                return;
            }
            SetTimer(None, 0, WATCHDOG_MS, None);
            // вартовий: коли надіслали пробу; до якого часу не перевіряти
            let mut probe_sent = false;
            let mut quiet_until = GetTickCount();
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.hwnd.0.is_null() {
                    match msg.message {
                        WM_RELEASE_ALT => release_alt(msg.wParam.0 as u16, msg.lParam.0 as u16),
                        WM_SEND_MASK => send_mask(),
                        WM_STALE_KEY => log_stale(msg.wParam.0 as u32),
                        WM_TIMER => {
                            let now = GetTickCount();
                            if probe_sent {
                                // проба вже пройшла б через наш перехоплювач (виклики перехоплювача обробляються
                                // раніше за WM_TIMER)
                                probe_sent = false;
                                if PROBE_SEEN.load(Ordering::Relaxed) {
                                    quiet_until = now.wrapping_add(PROBE_QUIET_MS);
                                } else {
                                    // перехоплювач клавіатури мертвий: ставимо обидва знову (старі прибираємо, щоб
                                    // подія не приходила двічі, якщо котрийсь ще живий)
                                    for h in [kb.take(), ms.take()].into_iter().flatten() {
                                        let _ = UnhookWindowsHookEx(h);
                                    }
                                    kb = set(WH_KEYBOARD_LL, Some(keyboard_proc));
                                    ms = set(WH_MOUSE_LL, Some(mouse_proc));
                                    LAST_SEEN.store(GetTickCount(), Ordering::Relaxed);
                                    log_rehook(kb.is_some() && ms.is_some());
                                }
                            } else if now.wrapping_sub(quiet_until) as i32 >= 0
                                && hooks_missed_input()
                                && foreground_is_ordinary()
                            {
                                probe_sent = send_probe();
                            }
                        }
                        _ => {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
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

/// Перехоплювач щойно бачив подію.
fn seen() {
    // SAFETY: без аргументів.
    LAST_SEEN.store(unsafe { GetTickCount() }, Ordering::Relaxed);
}

/// Windows отримала введення (клавіатура, миша), якого наші перехоплювачі не бачили вже понад UNSEEN_MS.
fn hooks_missed_input() -> bool {
    let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: структура правильного розміру, локальна.
    if !unsafe { GetLastInputInfo(&mut li) }.as_bool() {
        return false;
    }
    li.dwTime.wrapping_sub(LAST_SEEN.load(Ordering::Relaxed)) as i32 > UNSEEN_MS
}

/// Попереду звичайне вікно на нашому робочому столі: не від адміністратора (його натискань перехоплювач не бачить
/// за правилами Windows) і не екран блокування чи UAC (тоді вікна попереду для нас немає). Не з'ясували — false.
fn foreground_is_ordinary() -> bool {
    // SAFETY: дескриптори процесу й токена закриваються тут же; структура TOKEN_ELEVATION — локальна, свого розміру.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut token = HANDLE::default();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token).is_ok();
        let _ = CloseHandle(process);
        if !opened {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut TOKEN_ELEVATION as *mut std::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated == 0
    }
}

/// Проба: натискання непризначеної клавіші з позначкою OWN_PROBE. Живий перехоплювач її бачить і ковтає,
/// тож програми її не отримують. true — Windows прийняла обидві події.
fn send_probe() -> bool {
    PROBE_SEEN.store(false, Ordering::Relaxed);
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(VK_MASK), wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: OWN_PROBE },
        },
    };
    let inputs = [key(Default::default()), key(KEYEVENTF_KEYUP)];
    // SAFETY: масив INPUT правильно заповнений, розмір структури — її справжній розмір.
    unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) == 2 }
}

/// Записати в журнал в окремому потоці: потік перехоплювача не повинен чекати на файл (антивірус, диск),
/// бо поки він чекає, гальмує вся клавіатура, а задовге очікування Windows карає зняттям перехоплювача.
fn log_later(line: String) {
    let _ = std::thread::Builder::new().name("voice.keys.log".into()).spawn(move || voice_core::log::log(&line));
}

fn log_rehook(ok: bool) {
    let now = mono_now();
    let last = f64::from_bits(REHOOK_LOGGED_AT.load(Ordering::Relaxed));
    if last > 0.0 && now - last < 300.0 {
        return;
    }
    REHOOK_LOGGED_AT.store(now.to_bits(), Ordering::Relaxed);
    log_later(if ok {
        "клавіші: Windows зняла перехоплювач (не бачив натискань і проби), поставив знову".into()
    } else {
        "клавіші: перехоплювач не вдалося поставити знову, спробую ще".into()
    });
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
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(VK_MASK), wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: OWN_INPUT },
        },
    };
    let inputs = [key(Default::default()), key(KEYEVENTF_KEYUP)];
    // SAFETY: масив INPUT правильно заповнений, розмір структури — її справжній розмір.
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Попросити потік перехоплювача підкинути маску (одразу, щойно процедура перехоплення поверне керування).
fn post_send_mask() {
    let t = HOOK_THREAD.load(Ordering::Relaxed);
    if t != 0 {
        // SAFETY: повідомлення без вказівників.
        let _ = unsafe { PostThreadMessageW(t, WM_SEND_MASK, WPARAM(0), LPARAM(0)) };
    }
}

/// Маска, а за нею — відпускання Alt, яке ми проковтнули (одним пакетом, щоб між ними нічого не вклинилось).
fn release_alt(vk: u16, scan: u16) {
    let key = |vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: OWN_INPUT },
        },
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
        log_later(format!("Alt: не вдалося відтворити відпускання ({n}/3)"));
    }
}

/// Попросити потік перехоплювача відтворити відпускання Alt (сама процедура перехоплення має повернутись швидко).
fn post_release_alt(vk: u32, scan: u32) -> bool {
    let t = HOOK_THREAD.load(Ordering::Relaxed);
    // SAFETY: повідомлення без вказівників — лише числа.
    t != 0 && unsafe { PostThreadMessageW(t, WM_RELEASE_ALT, WPARAM(vk as usize), LPARAM((scan & 0xFF) as isize)) }.is_ok()
}

/// Чи затиснута клавіша, на думку самої Windows. Для клавіші, чия подія зараз у перехоплювачі, — стан до цієї події.
fn down_now(vk: u32) -> bool {
    // SAFETY: запит стану клавіші, без побічних ефектів.
    (unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000) != 0
}

/// Прибрати з `held` модифікатори, які Windows уже вважає відпущеними (їхнє відпускання до нас не дійшло).
/// Клавішу поточного відпускання не чіпаємо: її стан «до події» ще «затиснута».
fn drop_stale(t: &mut Tap, vk: u32, up: bool) {
    let stale: Vec<u32> = t.held.iter().copied().filter(|&h| !(up && h == vk) && !down_now(h)).collect();
    if stale.is_empty() {
        return;
    }
    let codes = trigger_codes();
    for h in &stale {
        t.held.remove(h);
        post_stale(*h);
    }
    // загубилось відпускання самого тригера — його «натискання» вже не тап
    if stale.iter().any(|h| *h == vk || codes.contains(h)) {
        t.down_at = None;
        t.first_up_at = None;
    }
}

/// Попросити потік перехоплювача записати в журнал, що клавіша залипла (запис у файл — не з процедури перехоплення).
fn post_stale(vk: u32) {
    let t = HOOK_THREAD.load(Ordering::Relaxed);
    if t != 0 {
        // SAFETY: повідомлення без вказівників — лише число.
        let _ = unsafe { PostThreadMessageW(t, WM_STALE_KEY, WPARAM(vk as usize), LPARAM(0)) };
    }
}

fn log_stale(vk: u32) {
    let now = mono_now();
    let last = f64::from_bits(STALE_LOGGED_AT.load(Ordering::Relaxed));
    if last > 0.0 && now - last < 10.0 {
        return;
    }
    STALE_LOGGED_AT.store(now.to_bits(), Ordering::Relaxed);
    // назва клавіші — лише для журналу (усередині log_later: перевірка перекладів її не шукає)
    log_later(format!(
        "клавіші: {} уже відпущено, але відпускання до Voice не дійшло, скинуто",
        match vk {
            VK_SHIFT_L => "лівий Shift",
            VK_SHIFT_R => "правий Shift",
            VK_CTRL_L => "лівий Ctrl",
            VK_CTRL_R => "правий Ctrl",
            VK_ALT_L => "лівий Alt",
            VK_ALT_R => "правий Alt",
            VK_WIN_L | VK_WIN_R => "Win",
            _ => "модифікатор",
        }
    ));
}

/// true — подію проковтнути. `own` — натискання, яке підкинув сам Voice.
fn on_key(vk: u32, scan: u32, up: bool, own: bool) -> bool {
    if own || (vk == VK_CTRL_L && scan == SC_ALTGR_CTRL) {
        return false; // свої ж Ctrl+V, маска й відпускання Alt, і фальшивий Ctrl від AltGr
    }
    // м'ютекс «отруїти» може лише паніка тут же, у catch_unwind: стан цілий, працюємо далі (інакше тригер помер би назавжди)
    let mut g = TAP.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(t) = g.as_mut() else { return false };
    let now = mono_now();
    drop_stale(t, vk, up);
    if is_modifier(vk) {
        let repeat = !up && t.held.contains(&vk);
        if up {
            if !t.held.remove(&vk) {
                // відпускання без натискання (натискання бачило вікно від адміністратора чи інший перехоплювач,
                // або це його повтор від програми перепризначення) — не подія для тапу
                return false;
            }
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
                post_send_mask();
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
    // звичайна клавіша; давній запис у swallow_up — відпускання загубилось: це вже чужа подія, не ковтаємо
    let ours = t.swallow_up.remove(&vk).is_some_and(|at| now - at < SWALLOW_REPEAT_MAX);
    if up {
        return ours;
    }
    if ours {
        // автоповтор клавіші, яку ми ковтаємо: ковтаємо до відпускання, навіть якщо все вже змінилось (запис
        // скасовано, Alt відпущено), інакше повтори Esc чи Ctrl+V дійшли б до програми
        t.swallow_up.insert(vk, now);
        return true;
    }
    t.down_at = None;
    t.first_up_at = None; // натиснута звичайна клавіша — це не тап
    let has = |codes: &[u32]| codes.iter().any(|c| t.held.contains(c));
    let ctrl = has(&[VK_CTRL_L, VK_CTRL_R, VK_CONTROL]);
    let shift = has(&[VK_SHIFT_L, VK_SHIFT_R, VK_SHIFT]);
    let win = has(&[VK_WIN_L, VK_WIN_R]);
    let lalt = t.held.contains(&VK_ALT_L);
    // загальний код Alt (від чужого SendInput) — невідомо, лівий чи правий: тоді Ctrl+Alt+… не наші
    let other_alt = has(&[VK_ALT_R, VK_MENU]);
    if vk == VK_ESCAPE && t.held.is_empty() && RECORDING.load(Ordering::Relaxed) {
        fire(KeyAction::Cancel);
        t.swallow_up.insert(vk, now);
        return true;
    }
    if ctrl && lalt && !other_alt && !shift && !win {
        let action = match scan {
            SC_V => Some(KeyAction::PasteLast),
            SC_C => Some(KeyAction::CopyLast),
            SC_H => Some(KeyAction::History),
            _ => None,
        };
        if let Some(a) = action {
            fire(a);
            t.swallow_up.insert(vk, now);
            return true;
        }
    }
    false
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        seen();
        // SAFETY: для WH_KEYBOARD_LL lparam — вказівник на KBDLLHOOKSTRUCT, дійсний під час виклику.
        let k = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let up = k.flags.0 & LLKHF_UP.0 != 0;
        let injected = k.flags.0 & LLKHF_INJECTED.0 != 0;
        if injected && k.dwExtraInfo == OWN_PROBE {
            PROBE_SEEN.store(true, Ordering::Relaxed);
            return LRESULT(1); // проба — лише для вартового, програмам вона ні до чого
        }
        let own = injected && k.dwExtraInfo == OWN_INPUT;
        let scan = k.scanCode | if k.flags.0 & 1 != 0 { 0x100 } else { 0 };
        let swallow = std::panic::catch_unwind(|| on_key(k.vkCode, scan, up, own)).unwrap_or(false);
        if swallow {
            return LRESULT(1);
        }
    }
    // SAFETY: передаємо подію далі за правилами Win32.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        seen();
    }
    if code >= 0 && matches!(wparam.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN) {
        // клацання мишею (наприклад, Shift+клік) — це не тап
        if let Some(t) = TAP.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            t.down_at = None;
            t.first_up_at = None;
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
