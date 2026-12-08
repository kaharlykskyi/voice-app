//! Смужка Voice (як BarController у Swift): стан і анімація — voice-bar, кадр малюється в пікселях
//! і показується прозорим вікном поверх усього, що не забирає фокус і пропускає клацання.
//! Де саме — обирають у налаштуваннях (BarPlace): вгорі чи внизу, ліворуч, посередині чи праворуч.
use crate::platform::{bar_area, Overlay, WorkArea};
use voice_bar::{BarModel, BarPlace, BarState, BarStyle, CAPSULE_BOTTOM, CAPSULE_SIDE};
use voice_core::time::mono_now;

/// Розмір вікна смужки в точках (як barPanelSize на Mac).
pub const PANEL_W: f32 = 460.0;
pub const PANEL_H: f32 = 96.0;

pub struct BarView {
    pub model: BarModel,
    overlay: Option<Overlay>,
    area: WorkArea,
    visible: bool,
    hide_at: Option<f64>,
    out_at: Option<f64>,
}

impl BarView {
    pub fn new() -> BarView {
        BarView {
            model: BarModel::new(),
            overlay: Overlay::new(),
            area: bar_area(),
            visible: false,
            hide_at: None,
            out_at: None,
        }
    }

    pub fn set_style(&mut self, id: &str) {
        self.model.style = BarStyle::parse(id).unwrap_or(BarStyle::Wave);
    }

    /// Нове місце смужки. Якщо її зараз видно (іде диктовка), наступний кадр уже на новому місці.
    pub fn set_place(&mut self, id: &str) {
        self.model.place = BarPlace::parse(id).unwrap_or_default();
    }

    /// Сховати одразу, без анімації: щоб показати знову вже на новому місці.
    pub fn hide_now(&mut self) {
        self.hide_at = None;
        self.out_at = None;
        self.visible = false;
        if let Some(o) = self.overlay.as_mut() {
            o.hide();
        }
    }

    /// Підписи «Вставлено» і «Розпізнаю» мовою інтерфейсу.
    pub fn set_titles(&mut self) {
        self.model.done_title = crate::i18n::t(voice_bar::DONE_TITLE).to_string();
        self.model.transcribing_title = crate::i18n::t(voice_bar::TRANSCRIBING_TITLE).to_string();
    }

    pub fn begin_recording(&mut self) {
        self.model.begin_recording(mono_now());
    }

    pub fn level(&mut self, v: f32, t: f64, bands: &[f32]) {
        self.model.level(v, t, if bands.is_empty() { None } else { Some(bands) });
    }

    /// Показати стан; `hide_after` — сховати само через стільки секунд.
    pub fn show(&mut self, s: BarState, hide_after: Option<f64>) {
        let now = mono_now();
        self.hide_at = hide_after.map(|d| now + d);
        self.out_at = None;
        let appearing = !self.visible || self.model.hiding();
        if appearing && !self.visible {
            self.area = bar_area();
        }
        self.model.set(s, now, appearing);
        self.visible = true;
    }

    pub fn hide(&mut self) {
        self.hide_at = None;
        if !self.visible || self.model.hiding() {
            return;
        }
        let now = mono_now();
        self.model.start_hide(now);
        self.out_at = Some(now + 0.26);
    }

    pub fn visible(&self) -> bool {
        self.visible
    }

    /// Кадр: сховати, якщо час, і намалювати. true — показується (потрібні ще кадри).
    pub fn tick(&mut self) -> bool {
        let now = mono_now();
        if self.hide_at.is_some_and(|t| now >= t) {
            self.hide();
        }
        if self.out_at.is_some_and(|t| now >= t) {
            self.out_at = None;
            self.visible = false;
            if let Some(o) = self.overlay.as_mut() {
                o.hide();
            }
            return false;
        }
        if !self.visible {
            return false;
        }
        let Some(o) = self.overlay.as_mut() else { return true };
        let a = self.area;
        let w = (PANEL_W * a.scale).round() as u32;
        let h = (PANEL_H * a.scale).round() as u32;
        let pm = voice_bar::render(&self.model, now, w, h, a.scale);
        let (x, y) = origin(self.model.place, a, w as i32, h as i32);
        o.show(x, y, w, h, pm.data());
        true
    }
}

/// Де вікно смужки (фізичні пікселі) для місця `p` у робочій області (без панелі задач): від краю екрана
/// до капсули — CAPSULE_BOTTOM і знизу чи згори, і збоку, тож у кутку відступи однакові (як position() у Bar.swift).
/// Усередині вікна капсула стоїть за CAPSULE_SIDE від бічного краю (voice_bar::place_center).
fn origin(p: BarPlace, a: WorkArea, w: i32, h: i32) -> (i32, i32) {
    let inset = ((CAPSULE_BOTTOM - CAPSULE_SIDE) * a.scale).round() as i32;
    let x = match p.column() {
        c if c < 0 => a.left + inset,
        c if c > 0 => a.right - w - inset,
        _ => (a.left + a.right) / 2 - w / 2,
    };
    let y = if p.top() { a.top } else { a.bottom - h };
    (x, y)
}

impl Default for BarView {
    fn default() -> Self {
        BarView::new()
    }
}
