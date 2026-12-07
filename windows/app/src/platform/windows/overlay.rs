//! Смужка поверх усіх вікон: прозоре «шарове» вікно (WS_EX_LAYERED), крізь яке проходять клацання і яке
//! ніколи не забирає фокус. Кадр малює voice-bar у пікселях; сюди він приходить як RGBA з premultiplied alpha.
//! Тут же — приховане вікно-повідомлень: власник буфера обміну.
use crate::platform::WorkArea;
use std::cell::Cell;
use std::ffi::c_void;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, MonitorFromPoint,
    MonitorFromWindow, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetCursorPos, GetForegroundWindow, RegisterClassW, ShowWindow, UpdateLayeredWindow,
    HWND_MESSAGE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WINDOW_EX_STYLE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: стандартна обробка повідомлень.
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn register(class: &str) -> Vec<u16> {
    let name = wide(class);
    // SAFETY: клас реєструється один раз на ім'я; повторна реєстрація просто не вдається — це не страшно.
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(name.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&wc);
    }
    name
}

thread_local! {
    static MSG_WINDOW: Cell<isize> = const { Cell::new(0) };
}

/// Приховане вікно-повідомлень цього потоку (власник буфера обміну). Створюється при першій потребі.
pub fn message_window() -> Option<HWND> {
    let h = MSG_WINDOW.with(|c| c.get());
    if h != 0 {
        return Some(HWND(h as *mut c_void));
    }
    let class = register("VoiceMessages");
    // SAFETY: вікно-повідомлень без видимих частин; живе до кінця програми.
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            PCWSTR(class.as_ptr()),
            PCWSTR(class.as_ptr()),
            Default::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            GetModuleHandleW(None).ok().map(|h| h.into()),
            None,
        )
        .ok()?
    };
    MSG_WINDOW.with(|c| c.set(hwnd.0 as isize));
    Some(hwnd)
}

/// Де показувати смужку: робоча область (без панелі задач) монітора, де програма попереду (інакше — де мишка),
/// і масштаб цього монітора (1.0 = 96 dpi).
pub fn bar_area() -> WorkArea {
    // SAFETY: запити геометрії моніторів.
    unsafe {
        let fg = GetForegroundWindow();
        let mon = if !fg.0.is_null() {
            MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST)
        } else {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST)
        };
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let r: RECT = mi.rcWork;
        WorkArea { left: r.left, top: r.top, right: r.right, bottom: r.bottom, scale: dx as f32 / 96.0 }
    }
}

/// Робоча область монітора, де точка (фізичні пікселі) — для панелі біля значка в треї.
pub fn work_area_at(x: i32, y: i32) -> WorkArea {
    // SAFETY: запити геометрії моніторів.
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let r: RECT = mi.rcWork;
        WorkArea { left: r.left, top: r.top, right: r.right, bottom: r.bottom, scale: dx as f32 / 96.0 }
    }
}

pub struct Overlay {
    hwnd: HWND,
    dc: HDC,
    bmp: HBITMAP,
    bits: *mut u8,
    size: (i32, i32),
    visible: bool,
}

impl Overlay {
    pub fn new() -> Option<Overlay> {
        let class = register("VoiceBar");
        // SAFETY: вікно створюється в цьому (головному) потоці; повідомлення обробляє цикл подій програми.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(class.as_ptr()),
                PCWSTR(wide("Voice").as_ptr()),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                GetModuleHandleW(None).ok().map(|h| h.into()),
                None,
            )
            .ok()?
        };
        // SAFETY: контекст пам'яті для бітмапа кадру.
        let dc = unsafe { CreateCompatibleDC(None) };
        Some(Overlay { hwnd, dc, bmp: HBITMAP::default(), bits: std::ptr::null_mut(), size: (0, 0), visible: false })
    }

    fn ensure_bitmap(&mut self, w: i32, h: i32) -> bool {
        if self.size == (w, h) && !self.bits.is_null() {
            return true;
        }
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: старий бітмап звільняється; новий DIB має рівно w*h*4 байтів за адресою bits.
        unsafe {
            let screen = GetDC(None);
            let Ok(bmp) = CreateDIBSection(Some(screen), &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                ReleaseDC(None, screen);
                return false;
            };
            ReleaseDC(None, screen);
            SelectObject(self.dc, HGDIOBJ(bmp.0));
            if !self.bmp.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.bmp.0));
            }
            self.bmp = bmp;
        }
        self.bits = bits as *mut u8;
        self.size = (w, h);
        true
    }

    /// Показати кадр (RGBA, premultiplied) у прямокутнику екрана (фізичні пікселі).
    pub fn show(&mut self, x: i32, y: i32, w: u32, h: u32, rgba: &[u8]) {
        if w == 0 || h == 0 || rgba.len() < (w * h * 4) as usize || !self.ensure_bitmap(w as i32, h as i32) {
            return;
        }
        // SAFETY: bits вказує на DIB розміром w*h*4 (ensure_bitmap); копіюємо з перестановкою RGBA → BGRA.
        unsafe {
            let dst = std::slice::from_raw_parts_mut(self.bits, (w * h * 4) as usize);
            for (d, s) in dst.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = s[3];
            }
            let pos = POINT { x, y };
            let size = SIZE { cx: w as i32, cy: h as i32 };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&pos),
                Some(&size),
                Some(self.dc),
                Some(&src),
                Default::default(),
                Some(&blend),
                ULW_ALPHA,
            );
            if !self.visible {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.visible = true;
            }
        }
    }

    pub fn hide(&mut self) {
        if self.visible {
            // SAFETY: просто сховати своє вікно.
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
    }

    pub fn visible(&self) -> bool {
        self.visible
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        // SAFETY: звільняємо свої GDI-об'єкти.
        unsafe {
            if !self.bmp.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.bmp.0));
            }
            let _ = DeleteDC(self.dc);
        }
    }
}
