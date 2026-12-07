//! Windows: буфер обміну, вставка (Ctrl+V), програма попереду, значки .exe, автозапуск, доступ до мікрофона,
//! один екземпляр, відкрити посилання/файл. Клавіші — hook.rs, смужка поверх усього — overlay.rs.
mod hook;
mod overlay;

pub use hook::{install as install_keys, installed as keys_installed, set_recording, set_trigger};
pub use overlay::{bar_area, work_area_at, Overlay};

use std::ffi::c_void;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HGLOBAL, HWND, MAX_PATH};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    HGDIOBJ,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
    REG_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
};
use windows::Win32::UI::Shell::{ShellExecuteW, SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetClassNameW, GetForegroundWindow, GetIconInfo, GetWindowThreadProcessId, IsWindow, SetForegroundWindow,
    ICONINFO, SW_SHOWNORMAL,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// MARK: - Один екземпляр

/// false — Voice уже працює (два слухачі клавіш вставили б текст двічі).
pub fn single_instance() -> bool {
    let name = wide("Local\\Voice-dictation-com.8gate.voice");
    // SAFETY: ім'я — рядок із нулем у кінці; м'ютекс навмисно лишається відкритим до виходу.
    unsafe {
        let h = CreateMutexW(None, true, PCWSTR(name.as_ptr()));
        !(h.is_err() || GetLastError() == ERROR_ALREADY_EXISTS)
    }
}

// MARK: - Відкрити

fn shell_open(target: &str, params: Option<&str>) {
    let op = wide("open");
    let t = wide(target);
    let p = params.map(wide);
    // SAFETY: рядки з нулем у кінці живуть до кінця виклику.
    unsafe {
        ShellExecuteW(
            None,
            PCWSTR(op.as_ptr()),
            PCWSTR(t.as_ptr()),
            p.as_ref().map(|p| PCWSTR(p.as_ptr())).unwrap_or(PCWSTR::null()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn open_url(url: &str) {
    shell_open(url, None);
}

/// Відкрити файл програмою за замовчуванням (словник — у Блокноті тощо).
pub fn open_path(path: &str) {
    shell_open(path, None);
}

/// Показати файл у Провіднику.
pub fn reveal(path: &str) {
    shell_open("explorer.exe", Some(&format!("/select,\"{path}\"")));
}

pub fn open_mic_settings() {
    open_url("ms-settings:privacy-microphone");
}

// MARK: - Мікрофон

fn reg_string(root: HKEY, path: &str, name: &str) -> Option<String> {
    let p = wide(path);
    let n = wide(name);
    let mut buf = vec![0u16; 512];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: буфер і його розмір у байтах передаються разом.
    let r = unsafe {
        RegGetValueW(
            root,
            PCWSTR(p.as_ptr()),
            PCWSTR(n.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        )
    };
    if r.is_err() {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len.min(buf.len())]))
}

/// Чи дозволено програмам слухати мікрофон (Параметри → Конфіденційність → Мікрофон).
pub fn mic_allowed() -> bool {
    let base = "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone";
    let deny = |p: &str| reg_string(HKEY_CURRENT_USER, p, "Value").is_some_and(|v| v.eq_ignore_ascii_case("Deny"));
    !(deny(base) || deny(&format!("{base}\\NonPackaged")))
}

// MARK: - Автозапуск

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

pub fn launch_at_login() -> bool {
    reg_string(HKEY_CURRENT_USER, RUN_KEY, "Voice").is_some()
}

pub fn set_launch_at_login(on: bool) -> Result<(), String> {
    let p = wide(RUN_KEY);
    let n = wide("Voice");
    let mut key = HKEY::default();
    // SAFETY: ключ відкривається й закривається тут же; дані — рядок UTF-16 з нулем.
    unsafe {
        RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(p.as_ptr()), None, KEY_SET_VALUE, &mut key).ok().map_err(|e| e.to_string())?;
        let r = if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let v = wide(&format!("\"{}\"", exe.display()));
            let bytes = std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2);
            RegSetValueExW(key, PCWSTR(n.as_ptr()), None, REG_SZ, Some(bytes))
        } else {
            RegDeleteValueW(key, PCWSTR(n.as_ptr()))
        };
        let _ = RegCloseKey(key);
        r.ok().map_err(|e| e.to_string())
    }
}

// MARK: - Програма попереду

/// Вікна самої оболонки (панель задач, робочий стіл) — не «програма, куди вставляти».
pub(crate) fn is_shell_window(hwnd: HWND) -> bool {
    let mut buf = [0u16; 128];
    // SAFETY: буфер фіксованого розміру, функція пише не більше за нього.
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    let class = String::from_utf16_lossy(&buf[..n]);
    matches!(
        class.as_str(),
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Progman" | "WorkerW" | "NotifyIconOverflowWindow" | "TopLevelWindowForOverflowXamlIsland"
    )
}

fn process_path(hwnd: HWND) -> Option<String> {
    let mut pid = 0u32;
    // SAFETY: дескриптор процесу закривається одразу після запиту шляху.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; MAX_PATH as usize * 4];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Назва програми з її .exe (FileDescription), інакше — ім'я файлу.
fn exe_title(path: &str) -> String {
    voice_core::history::app_display_name(path)
}

/// Програма попереду: (назва, шлях до .exe). None — попереду сам Voice чи нічого.
pub fn frontmost_app() -> Option<(String, String)> {
    // SAFETY: просто запит дескриптора вікна.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    let mut pid = 0u32;
    // SAFETY: hwnd дійсний (щойно отриманий).
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    // SAFETY: без аргументів.
    if pid == unsafe { GetCurrentProcessId() } {
        return None;
    }
    let path = process_path(hwnd)?;
    Some((exe_title(&path), path))
}

pub fn frontmost_is_self() -> bool {
    // SAFETY: запити без побічних ефектів.
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid == GetCurrentProcessId()
    }
}

/// Повернути на передній план програму, що була там до панелі Voice (щоб «Вставити» вставило туди).
pub fn restore_last_app() -> bool {
    let h = HWND(hook::last_app_window() as *mut c_void);
    // SAFETY: перевіряємо, що вікно ще існує, перш ніж просити його наперед.
    unsafe { !h.0.is_null() && IsWindow(Some(h)).as_bool() && SetForegroundWindow(h).as_bool() }
}

// MARK: - Вставка

/// Чи затиснуті зараз Ctrl/Alt/Shift/Win (тоді Ctrl+V злився б із ними).
pub fn modifiers_held() -> bool {
    [0x10, 0x11, 0x12, 0x5B, 0x5C].iter().any(|&vk| {
        // SAFETY: запит стану клавіші.
        (unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000) != 0
    })
}

/// Ctrl+V у програму попереду (з віртуальними кодами і скан-кодами — так його розуміють усі програми).
/// У журнал — куди саме і чи Windows прийняла натискання (без тексту).
pub fn send_paste() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MapVirtualKeyW, MAPVK_VK_TO_VSC};
    let key = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                // SAFETY: просто переклад коду клавіші.
                wScan: unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16,
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                time: 0,
                dwExtraInfo: hook::OWN_INPUT, // перехоплювач Voice свої натискання пропускає
            },
        },
    };
    let inputs = [key(0x11, false), key(0x56, false), key(0x56, true), key(0x11, true)];
    // SAFETY: масив INPUT правильно заповнений.
    let n = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    // SAFETY: запити стану без побічних ефектів.
    let (fg, alt, ctrl) = unsafe { (GetForegroundWindow(), GetAsyncKeyState(0x12) as u16 & 0x8000 != 0, GetAsyncKeyState(0x11) as u16 & 0x8000 != 0) };
    let mut buf = [0u16; 128];
    // SAFETY: буфер фіксованого розміру.
    let cn = unsafe { GetClassNameW(fg, &mut buf) } as usize;
    let exe = process_path(fg).map(|p| exe_title(&p)).unwrap_or_else(|| "?".into());
    voice_core::vlog!(
        "вставка: Ctrl+V → {exe} ({}), Windows прийняла {n}/4, Alt {}, Ctrl {}",
        String::from_utf16_lossy(&buf[..cn]),
        if alt { "затиснутий" } else { "відпущений" },
        if ctrl { "затиснутий" } else { "відпущений" }
    );
}

// MARK: - Буфер обміну

/// Знімок буфера: усі формати, що лежать у пам'яті (без GDI-дескрипторів — Windows відтворить їх сама).
pub struct ClipSnapshot(Vec<(u32, Vec<u8>)>);

fn open_clipboard() -> bool {
    let owner = overlay::message_window();
    for _ in 0..10 {
        // SAFETY: власник — наше приховане вікно.
        if unsafe { OpenClipboard(owner) }.is_ok() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    false
}

pub fn clipboard_seq() -> u32 {
    // SAFETY: без аргументів.
    unsafe { GetClipboardSequenceNumber() }
}

pub fn clipboard_snapshot() -> ClipSnapshot {
    const GDI: [u32; 8] = [2, 3, 9, 14, 0x80, 0x82, 0x83, 0x8E];
    let mut out = Vec::new();
    if !open_clipboard() {
        return ClipSnapshot(out);
    }
    // SAFETY: буфер відкрито; кожен HGLOBAL блокується, копіюється й розблоковується.
    unsafe {
        let mut f = EnumClipboardFormats(0);
        while f != 0 {
            if !GDI.contains(&f) {
                if let Ok(h) = GetClipboardData(f) {
                    let g = HGLOBAL(h.0);
                    let size = GlobalSize(g);
                    let p = GlobalLock(g);
                    if !p.is_null() && size > 0 {
                        out.push((f, std::slice::from_raw_parts(p as *const u8, size).to_vec()));
                    }
                    let _ = GlobalUnlock(g);
                }
            }
            f = EnumClipboardFormats(f);
        }
        let _ = CloseClipboard();
    }
    ClipSnapshot(out)
}

fn put(format: u32, data: &[u8]) {
    // SAFETY: пам'ять виділяється для буфера обміну і після SetClipboardData належить йому.
    unsafe {
        let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1)) else { return };
        let p = GlobalLock(g);
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(data.as_ptr(), p as *mut u8, data.len());
        }
        let _ = GlobalUnlock(g);
        if let Err(e) = SetClipboardData(format, Some(HANDLE(g.0))) {
            voice_core::vlog!("буфер: формат {format} не записався: {e}");
        }
    }
}

/// Покласти текст у буфер. Повертає номер зміни буфера (щоб знати, чи його потім хтось чіпав).
/// Позначається як «не для історії буфера» — диктовки не засмічують Win+V.
pub fn clipboard_set_text(text: &str) -> u32 {
    let r = clipboard_set_text_inner(text);
    // перевірка: чи справді в буфері наш текст (у журнал — лише так/ні, без тексту)
    let ok = clipboard_text().is_some_and(|t| t == text);
    if !ok {
        voice_core::vlog!("буфер: текст не ліг у буфер обміну (вікно-власник: {})", if overlay::message_window().is_some() { "є" } else { "немає" });
    }
    r
}

fn clipboard_set_text_inner(text: &str) -> u32 {
    if !open_clipboard() {
        voice_core::vlog!("буфер: не вдалося відкрити буфер обміну");
    } else {
        let w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: буфер відкрито нами; дані копіюються у виділену пам'ять.
        unsafe {
            let _ = EmptyClipboard();
            let bytes = std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2);
            put(13, bytes); // CF_UNICODETEXT
            let name = wide("ExcludeClipboardContentFromMonitorProcessing");
            let f = RegisterClipboardFormatW(PCWSTR(name.as_ptr()));
            if f != 0 {
                put(f, &[0]);
            }
            let _ = CloseClipboard();
        }
    }
    clipboard_seq()
}

/// Повернути знімок, лише якщо за цей час буфер ніхто не змінив.
pub fn clipboard_restore(s: ClipSnapshot, if_seq: u32) {
    if clipboard_seq() != if_seq || !open_clipboard() {
        return;
    }
    // SAFETY: буфер відкрито нами.
    unsafe {
        let _ = EmptyClipboard();
        for (f, d) in &s.0 {
            put(*f, d);
        }
        let _ = CloseClipboard();
    }
}

/// Просто скопіювати текст (кнопка «Копіювати»): лишається в буфері, як завжди.
pub fn copy_text(text: &str) {
    if open_clipboard() {
        let w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: буфер відкрито нами.
        unsafe {
            let _ = EmptyClipboard();
            put(13, std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2));
            let _ = CloseClipboard();
        }
    }
}

/// Текст із буфера (щоб підставити ключ AssemblyAI, якщо він там).
pub fn clipboard_text() -> Option<String> {
    if !open_clipboard() {
        return None;
    }
    // SAFETY: буфер відкрито; рядок читається до нуля в межах розміру блоку.
    unsafe {
        let r = GetClipboardData(13).ok().and_then(|h| {
            let g = HGLOBAL(h.0);
            let size = GlobalSize(g) / 2;
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let s = std::slice::from_raw_parts(p, size);
            let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
            let t = String::from_utf16_lossy(&s[..end]);
            let _ = GlobalUnlock(g);
            Some(t)
        });
        let _ = CloseClipboard();
        r
    }
}

// MARK: - Значки програм

/// Значок програми з її .exe: (ширина, висота, RGBA).
pub fn exe_icon_rgba(path: &str) -> Option<(usize, usize, Vec<u8>)> {
    let p = wide(path);
    let mut info = SHFILEINFOW::default();
    // SAFETY: структури правильного розміру; значок і бітмапи звільняються в кінці.
    unsafe {
        let r = SHGetFileInfoW(
            PCWSTR(p.as_ptr()),
            Default::default(),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if r == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let mut ii = ICONINFO::default();
        let ok = GetIconInfo(info.hIcon, &mut ii).is_ok();
        let out = if ok { bitmap_rgba(ii.hbmColor) } else { None };
        if !ii.hbmColor.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(ii.hbmColor.0));
        }
        if !ii.hbmMask.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(ii.hbmMask.0));
        }
        let _ = DestroyIcon(info.hIcon);
        out
    }
}

unsafe fn bitmap_rgba(hbm: windows::Win32::Graphics::Gdi::HBITMAP) -> Option<(usize, usize, Vec<u8>)> {
    let mut bm = BITMAP::default();
    // SAFETY: (для всієї функції) розміри беруться з самого бітмапа; буфер точно на w*h*4 байтів.
    unsafe {
        if GetObjectW(HGDIOBJ(hbm.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void)) == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth as usize, bm.bmHeight as usize);
        if w == 0 || h == 0 {
            return None;
        }
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; w * h * 4];
        let dc = GetDC(None);
        let lines = GetDIBits(dc, hbm, 0, h as u32, Some(px.as_mut_ptr() as *mut c_void), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        if lines == 0 {
            return None;
        }
        let has_alpha = px.chunks_exact(4).any(|c| c[3] != 0);
        for c in px.chunks_exact_mut(4) {
            c.swap(0, 2); // BGRA → RGBA
            if !has_alpha {
                c[3] = 255;
            }
        }
        Some((w, h, px))
    }
}

// MARK: - Системні звуки

/// Звук самої Windows для набору «Системні Windows» (0 старт, 1 стоп, 2 помилка, 3 скасування).
pub fn play_system_sound(cue: u8) {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
    let alias = match cue {
        0 => "SystemNotification",
        1 => "SystemAsterisk",
        2 => "SystemHand",
        _ => "SystemExclamation",
    };
    let a = wide(alias);
    // SAFETY: рядок із нулем живе до кінця виклику; SND_ASYNC копіює назву.
    unsafe {
        let _ = PlaySoundW(PCWSTR(a.as_ptr()), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT);
    }
}

// MARK: - Вигляд панелі

/// Заокруглені кути (Windows 11) і тонка нейтральна рамка для вікна панелі.
pub fn style_popup(w: &winit::window::Window) {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(h) = w.window_handle() else { return };
    let RawWindowHandle::Win32(h) = h.as_raw() else { return };
    let hwnd = HWND(h.hwnd.get() as *mut c_void);
    let corner = DWMWCP_ROUND;
    let border: u32 = 0x0034_3230; // 0x00BBGGRR — темно-сірий
    // SAFETY: атрибути передаються вказівником на локальні значення правильного розміру; на Windows 10 просто не діє.
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as *const c_void, std::mem::size_of_val(&corner) as u32);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border as *const _ as *const c_void, 4);
    }
}

// MARK: - Видалити Voice

/// Прибрати все: автозапуск, теку даних (%APPDATA%\Voice) і саму програму — її видалювач (Inno Setup)
/// запускається тихо й прибирає Voice.exe, ярлик у меню «Пуск» і запис у «Програмах».
pub fn uninstall() {
    let _ = set_launch_at_login(false);
    let _ = std::fs::remove_dir_all(voice_core::paths::data_dir());
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())) {
        let un = dir.join("unins000.exe");
        if un.exists() {
            let _ = std::process::Command::new(un).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]).spawn();
        }
    }
}

// MARK: - Оновлення

/// Запустити завантажений встановлювач тихо: він закриє Voice, замінить Voice.exe і запустить нову версію
/// (у voice.iss — [Run] з Check: IsUpdate). Сторінки ключа немає: встановлення тихе.
pub fn run_installer(path: &std::path::Path) -> std::io::Result<()> {
    std::process::Command::new(path).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/UPDATE=1"]).spawn().map(|_| ())
}
