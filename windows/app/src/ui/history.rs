//! Вікно «Історія» — як вечірня студія звукозапису (порт HistoryWindow.swift).
//! Ліворуч — стрічка часу: кожна диктовка з часом, програмою, початком тексту і відбитком голосу;
//! колір точки на стрічці каже, що з нею сталося. Праворуч — обрана диктовка: велика хвиля-програвач
//! (клік чи протяг по ній — перемотати), сам текст книжковим шрифтом і дії.
//! Клавіші (`history_keys`): ↑↓ — інша диктовка, Enter або Ctrl+C — копіювати, пробіл — слухати, Ctrl+F — пошук.
//! Esc (закрити вікно) обробляє власник вікна.
//!
//! Тут же — спільні для вікон «Історія» і «Звуки» дрібниці: тло із зерном, жирний книжковий шрифт заголовків,
//! колір розжарення, градієнтні круг і обведення.
use super::widgets::*;
use crate::theme::{op, Palette};
use chrono::Datelike;
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Galley, Id, Layout, Pos2, Rect, Sense, Shape,
    Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};
use egui_phosphor::{fill as phf, regular as ph};
use std::collections::{HashMap, HashSet};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use voice_core::history::{Entry, EntryStatus, HistoryStore};
use voice_core::text::{clock, ua1, ua_plural, words_text};
use voice_core::time::{mono_now, Stamp};

/// Ширина лівої панелі (стрічки часу).
pub const SIDEBAR_WIDTH: f32 = 340.0;
/// Розмір вікна за замовчуванням і найменший (як на Mac).
pub const WINDOW_SIZE: Vec2 = Vec2::new(940.0, 640.0);
pub const MIN_SIZE: Vec2 = Vec2::new(780.0, 500.0);

// MARK: - Стан і дії

/// Стан вікна (як HistoryUI у Swift). Живе у власника вікна між кадрами.
#[derive(Clone, Debug)]
pub struct HistoryState {
    pub query: String,
    pub only_failed: bool,
    /// обрана диктовка; None — перша у списку
    pub selected_id: Option<String>,
    /// mono_now() вибору — для «малювання» хвилі
    pub selected_at: f64,
    /// напис угорі праворуч («Скопійовано»); з'являється через `flash`
    pub toast: Option<String>,
    pub toast_at: f64,
    /// яка диктовка зараз звучить (ставить програма, коли запускає/зупиняє відтворення)
    pub playing_id: Option<String>,
    /// які диктовки зараз розпізнаються повторно (ставить програма)
    pub retrying: HashSet<String>,
    /// поставити курсор у пошук (Ctrl+F) на наступному кадрі
    pub focus_search: bool,
    /// без анімацій
    pub reduce_motion: bool,
    scroll_to_selected: bool,
}

impl Default for HistoryState {
    fn default() -> Self {
        HistoryState {
            query: String::new(),
            only_failed: false,
            selected_id: None,
            selected_at: -10.0,
            toast: None,
            toast_at: -10.0,
            playing_id: None,
            retrying: HashSet::new(),
            focus_search: false,
            reduce_motion: false,
            scroll_to_selected: false,
        }
    }
}

impl HistoryState {
    /// Обрати диктовку (і прокрутити список до неї).
    pub fn select(&mut self, id: Option<String>) {
        if id == self.selected_id {
            return;
        }
        self.selected_id = id;
        self.selected_at = mono_now();
        self.scroll_to_selected = true;
    }

    /// Показати напис на 1,4 с («Скопійовано»).
    pub fn flash(&mut self, text: impl Into<String>) {
        self.toast = Some(text.into());
        self.toast_at = mono_now();
    }

    /// Обрана диктовка серед видимих (або перша видима).
    pub fn selected<'a>(&self, store: &'a HistoryStore) -> Option<&'a Entry> {
        let list = visible_entries(store, self);
        list.iter().find(|e| Some(&e.id) == self.selected_id.as_ref()).or(list.first()).copied()
    }

    fn move_selection(&mut self, store: &HistoryStore, d: i32) {
        let list = visible_entries(store, self);
        if list.is_empty() {
            return;
        }
        let cur = list.iter().position(|e| Some(&e.id) == self.selected_id.as_ref()).unwrap_or(0) as i32;
        let next = (cur + d).clamp(0, list.len() as i32 - 1) as usize;
        let id = list[next].id.clone();
        self.select(Some(id));
        self.scroll_to_selected = true;
    }
}

/// Що натиснули у вікні — виконує програма після кадру.
#[derive(Clone, Debug, PartialEq)]
pub enum HistoryAction {
    /// скопіювати текст диктовки в буфер (і `st.flash("Скопійовано")`)
    Copy(String),
    /// розпізнати запис ще раз (поки йде — id у `st.retrying`)
    Retry(String),
    /// слухати / пауза: якщо ця диктовка вже звучить — зупинити (`st.playing_id = None`), інакше почати (`= Some(id)`)
    Play(String),
    /// клік по хвилі: якщо ця диктовка звучить — перемотати на частку 0…1, інакше почати з цього місця
    Seek(String, f64),
    /// показати файл звуку в Провіднику
    Reveal(String),
    /// «‹ Назад»: закрити вікно й повернутися в панель
    Back,
}

/// Як грає обрана диктовка (для тієї, чий id у `playing_id`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaybackInfo {
    /// 0…1
    pub progress: f64,
    /// секунди від початку
    pub position: f64,
}

/// Що зараз видно в списку (той самий відбір і для вікна, і для клавіш).
pub fn visible_entries<'a>(store: &'a HistoryStore, st: &HistoryState) -> Vec<&'a Entry> {
    let q = st.query.trim().to_lowercase();
    store
        .entries
        .iter()
        .filter(|e| {
            e.status != EntryStatus::Discarded
                && (!st.only_failed || e.status == EntryStatus::Failed)
                && (q.is_empty()
                    || e.text.as_deref().unwrap_or("").to_lowercase().contains(&q)
                    || e.app_name.as_deref().unwrap_or("").to_lowercase().contains(&q))
        })
        .collect()
}

pub fn search_id() -> Id {
    Id::unique("voice-history-search")
}

// MARK: - Дати українською (як Fmt у Swift)

const WEEKDAYS: [&str; 7] = ["понеділок", "вівторок", "середа", "четвер", "п'ятниця", "субота", "неділя"];
const MONTHS: [&str; 12] = [
    "січня", "лютого", "березня", "квітня", "травня", "червня", "липня", "серпня", "вересня", "жовтня", "листопада",
    "грудня",
];

fn short_day(d: &Stamp) -> String {
    format!("{} {}", d.day(), MONTHS[d.month0() as usize])
}

/// «Сьогодні», «Вчора», «Середа, 3 грудня».
pub fn day_title(d: &Stamp) -> String {
    let today = voice_core::time::now().date_naive();
    let day = d.date_naive();
    if day == today {
        return "Сьогодні".into();
    }
    if today.pred_opt() == Some(day) {
        return "Вчора".into();
    }
    let s = format!("{}, {}", WEEKDAYS[d.weekday().num_days_from_monday() as usize], short_day(d));
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// «Сьогодні о 14:57», «Вчора о 09:12», «10 листопада о 12:00».
pub fn when(d: &Stamp) -> String {
    let today = voice_core::time::now().date_naive();
    let day = d.date_naive();
    let s = if day == today {
        "Сьогодні".to_string()
    } else if today.pred_opt() == Some(day) {
        "Вчора".to_string()
    } else {
        short_day(d)
    };
    format!("{s} о {}", d.format("%H:%M"))
}

// MARK: - Відбитки голосу

/// Скільки точок в обрисі гучності запису.
pub const WAVE_POINTS: usize = 160;

#[derive(Default)]
struct WaveCache {
    /// id → (файл, обрис)
    peaks: HashMap<String, (String, Vec<f32>)>,
    pending: HashSet<String>,
    /// файли, з яких обрис не вийшов (щоб не читати їх щокадру)
    failed: HashSet<String>,
    ctx: Option<egui::Context>,
}

/// Обриси гучності кожного запису (160 точок): рахуються у фоновому потоці з WAV і запам'ятовуються.
#[derive(Default)]
pub struct Waveforms {
    cache: Arc<Mutex<WaveCache>>,
    tx: Mutex<Option<mpsc::Sender<(String, String)>>>,
}

impl Waveforms {
    pub fn new() -> Self {
        Self::default()
    }

    /// Обрис запису; None — ще рахується (тоді вікно перемалюється, щойно буде готово), запис іде чи звуку немає.
    pub fn get(&self, e: &Entry) -> Option<Vec<f32>> {
        let file = e.audio_file.as_deref()?;
        {
            let c = self.cache.lock().ok()?;
            if let Some((f, p)) = c.peaks.get(&e.id) {
                if f == file {
                    return Some(p.clone());
                }
            }
            if e.busy() || c.pending.contains(&e.id) || c.failed.contains(file) {
                return None;
            }
        }
        self.request(&e.id, file);
        None
    }

    fn request(&self, id: &str, file: &str) {
        if let Ok(mut c) = self.cache.lock() {
            c.pending.insert(id.to_string());
        }
        let Ok(mut tx) = self.tx.lock() else { return };
        if tx.is_none() {
            let (s, r) = mpsc::channel::<(String, String)>();
            let cache = self.cache.clone();
            let spawned = std::thread::Builder::new().name("voice-waves".into()).spawn(move || {
                // потік живе, поки живе Waveforms (поки є відправник)
                for (id, file) in r {
                    let p = Self::compute(&file);
                    let ctx = {
                        let Ok(mut c) = cache.lock() else { break };
                        c.pending.remove(&id);
                        match p {
                            Some(p) => {
                                c.peaks.insert(id, (file, p));
                            }
                            None => {
                                c.failed.insert(file);
                            }
                        }
                        c.ctx.clone()
                    };
                    if let Some(ctx) = ctx {
                        ctx.request_repaint();
                    }
                }
            });
            if spawned.is_err() {
                return;
            }
            *tx = Some(s);
        }
        if let Some(s) = tx.as_ref() {
            let _ = s.send((id.to_string(), file.to_string()));
        }
    }

    /// Хто перемальовується, коли обрис готовий (history_ui ставить сам).
    pub fn attach(&self, ctx: &egui::Context) {
        if let Ok(mut c) = self.cache.lock() {
            if c.ctx.is_none() {
                c.ctx = Some(ctx.clone());
            }
        }
    }

    /// Для перевірки вигляду: порахувати одразу, без фону.
    pub fn preload(&self, list: &[Entry]) {
        for e in list.iter().filter(|e| !e.busy()) {
            if let Some(f) = e.audio_file.as_deref() {
                if let Some(p) = Self::compute(f) {
                    if let Ok(mut c) = self.cache.lock() {
                        c.peaks.insert(e.id.clone(), (f.to_string(), p));
                    }
                }
            }
        }
    }

    /// Забути обрис (наприклад, якщо файл звуку переписано).
    pub fn forget(&self, id: &str) {
        if let Ok(mut c) = self.cache.lock() {
            if let Some((f, _)) = c.peaks.remove(id) {
                c.failed.remove(&f);
            }
        }
    }

    /// Гучність (RMS) у 160 відрізках, нормована до найгучнішого, як Waveforms.compute у Swift.
    pub fn compute(path: &str) -> Option<Vec<f32>> {
        let d = std::fs::read(path).ok()?;
        if d.len() <= 44 + 64 {
            return None;
        }
        // справжні семпли з заголовка; якщо заголовок обірваний (запис упав) — усе після 44 байтів, як на Mac
        let samples = voice_core::wav::wav_samples(&d)
            .filter(|s| s.len() >= 32)
            .unwrap_or_else(|| d[44..].as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c)).collect());
        let n = samples.len();
        if n == 0 {
            return None;
        }
        let mut out = vec![0f32; WAVE_POINTS];
        for (b, o) in out.iter_mut().enumerate() {
            let a = b * n / WAVE_POINTS;
            let z = (a + 1).max((b + 1) * n / WAVE_POINTS).min(n);
            if a >= z {
                continue;
            }
            let sum: f64 = samples[a..z].iter().map(|&v| (v as f64) * (v as f64)).sum();
            *o = ((sum / (z - a) as f64).sqrt() / 32768.0) as f32;
        }
        let mx = out.iter().cloned().fold(0.0f32, f32::max).max(0.02);
        Some(out.into_iter().map(|v| (v / mx).powf(0.95)).collect())
    }
}

// MARK: - Спільний вигляд (і для вікна «Звуки»)

/// Висота рядка тексту SwiftUI для кегля `size` (SF / New York ≈ 1,2 кегля) — щоб відступи збігалися з Mac.
pub fn lh(size: f32) -> f32 {
    size * 1.2
}

fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

/// Колір розжарення: 0 — жар, 0,55 — бурштин, 1 — нитка (glow() у Bar.swift).
pub fn glow_color(u: f64) -> Color32 {
    let u = clamp01(u) as f32;
    if u < 0.55 {
        lerp_color(Palette::EMBER, Palette::AMBER, u / 0.55)
    } else {
        lerp_color(Palette::AMBER, Palette::FILAMENT, (u - 0.55) / 0.45)
    }
}

/// Колір у точці t (0…1) градієнта з кількох кольорів.
pub fn sample_gradient(colors: &[Color32], t: f32) -> Color32 {
    if colors.len() < 2 {
        return colors.first().copied().unwrap_or(Color32::WHITE);
    }
    let u = t.clamp(0.0, 1.0) * (colors.len() - 1) as f32;
    let k = (u.floor() as usize).min(colors.len() - 2);
    lerp_color(colors[k], colors[k + 1], u - k as f32)
}

/// SwiftUI-тінь радіуса `r` (σ≈r/2) — у ширину розмиття egui.
pub fn soft_shadow(ui: &Ui, rect: Rect, corner: f32, color: Color32, r: f32, offset: Vec2) {
    glow(ui, rect, corner, color, r * 2.0, offset);
}

const TITLE_FONT: &str = "ui-serif-bold";
const TITLE_FAMILY: &str = "serif-bold";

/// Жирний книжковий шрифт заголовків (Georgia Bold — замість New York Semibold на Mac).
/// Додається до шрифтів egui (поверх theme::install_fonts); якщо файлу немає — заголовки звичайною Georgia.
pub fn install_title_font(ctx: &egui::Context) {
    static BYTES: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    let bytes = BYTES.get_or_init(|| {
        let f = crate::theme::fonts_dir();
        [
            format!("{f}\\georgiab.ttf"),
            "/System/Library/Fonts/Supplemental/Georgia Bold.ttf".to_string(),
            "/Library/Fonts/Georgia Bold.ttf".to_string(),
        ]
        .iter()
        .find_map(|p| std::fs::read(p).ok())
    });
    let Some(bytes) = bytes else { return };
    let flag = Id::unique("voice-title-font-asked");
    let present = ctx.fonts(|f| f.definitions().font_data.contains_key(TITLE_FONT));
    if present {
        ctx.data_mut(|d| d.remove::<bool>(flag));
        return;
    }
    if ctx.data(|d| d.get_temp::<bool>(flag)).is_some() {
        return; // уже попросили — додасться з початком наступного кадру
    }
    ctx.data_mut(|d| d.insert_temp(flag, true));
    ctx.add_font(egui::epaint::text::FontInsert::new(
        TITLE_FONT,
        egui::FontData::from_static(bytes.as_slice()),
        vec![egui::epaint::text::InsertFontFamily {
            family: FontFamily::Name(TITLE_FAMILY.into()),
            priority: egui::epaint::text::FontPriority::Highest,
        }],
    ));
}

/// Шрифт заголовків («Історія», «Сьогодні», назви наборів звуків).
pub fn font_title(ui: &Ui, size: f32) -> FontId {
    let fam = FontFamily::Name(TITLE_FAMILY.into());
    if ui.ctx().fonts(|f| f.definitions().families.contains_key(&fam)) {
        FontId::new(size, fam)
    } else {
        font_serif(size)
    }
}

fn grain_texture(ctx: &egui::Context) -> egui::TextureId {
    let id = Id::unique("voice-grain");
    if let Some(h) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return h.id();
    }
    let side = 96usize;
    let mut seed: u32 = 0x9E37_79B9;
    let px: Vec<Color32> = (0..side * side)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            Color32::from_gray(seed as u8)
        })
        .collect();
    let opts = egui::TextureOptions {
        magnification: egui::TextureFilter::Nearest,
        minification: egui::TextureFilter::Nearest,
        wrap_mode: egui::TextureWrapMode::Repeat,
        mipmap_mode: None,
    };
    let h = ctx.load_texture("voice-grain", egui::ColorImage::new([side, side], px), opts);
    let tid = h.id();
    ctx.data_mut(|d| d.insert_temp(id, h));
    tid
}

/// Тло вікна: нейтральний графіт і ледь помітне зерно — щоб поверхня не була пластиковою (StudioBackdrop).
pub fn studio_backdrop(ui: &Ui, rect: Rect) {
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::ZERO, Palette::SMOKE);
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(rect.width() / 96.0, rect.height() / 96.0));
    p.image(grain_texture(ui.ctx()), rect, uv, Color32::from_white_alpha(8));
}

/// Круг із лінійним градієнтом уздовж `dir` (по діагоналі — як LinearGradient topLeading→bottomTrailing).
pub fn gradient_circle(ui: &Ui, c: Pos2, r: f32, colors: &[Color32], dir: Vec2) {
    let dir = dir.normalized();
    // градієнт іде через увесь квадрат-рамку, тож по діагоналі його кінці — у кутах квадрата
    let span = r * (dir.x.abs() + dir.y.abs());
    let at = |p: Pos2| sample_gradient(colors, (p - c).dot(dir) / (2.0 * span) + 0.5);
    let feather = 1.0 / ui.ctx().pixels_per_point();
    let n = 72u32;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c, at(c));
    for i in 0..n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let d = vec2(a.cos(), a.sin());
        let inner = c + d * (r - feather / 2.0);
        mesh.colored_vertex(inner, at(inner));
        mesh.colored_vertex(c + d * (r + feather / 2.0), Color32::TRANSPARENT);
    }
    for i in 0..n {
        let (a, b) = (1 + 2 * i, 1 + 2 * ((i + 1) % n));
        mesh.add_triangle(0, a, b);
        mesh.add_triangle(a, a + 1, b + 1);
        mesh.add_triangle(a, b + 1, b);
    }
    ui.painter().add(Shape::mesh(mesh));
}

fn rounded_rect_points(r: Rect, radius: f32) -> Vec<Pos2> {
    let rad = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    let centers = [
        (pos2(r.right() - rad, r.top() + rad), -90.0f32),
        (pos2(r.right() - rad, r.bottom() - rad), 0.0),
        (pos2(r.left() + rad, r.bottom() - rad), 90.0),
        (pos2(r.left() + rad, r.top() + rad), 180.0),
    ];
    let mut pts = Vec::with_capacity(4 * 13);
    for (c, a0) in centers {
        for k in 0..=12 {
            let a = (a0 + 90.0 * k as f32 / 12.0).to_radians();
            pts.push(c + vec2(a.cos(), a.sin()) * rad);
        }
    }
    pts
}

/// Обведення заокругленого прямокутника з градієнтом згори вниз (strokeBorder з LinearGradient).
pub fn gradient_border(ui: &Ui, rect: Rect, radius: f32, top: Color32, bottom: Color32, width: f32) {
    let r = rect.shrink(width / 2.0);
    let pts = rounded_rect_points(r, radius - width / 2.0);
    let color = egui::epaint::ColorMode::UV(Arc::new(move |b: Rect, p: Pos2| {
        lerp_color(top, bottom, ((p.y - b.top()) / b.height().max(1.0)).clamp(0.0, 1.0))
    }));
    let stroke = egui::epaint::PathStroke { width, color, kind: StrokeKind::Middle };
    ui.painter().add(Shape::Path(egui::epaint::PathShape {
        points: pts,
        closed: true,
        fill: Color32::TRANSPARENT,
        stroke,
    }));
}

/// Значок програми, куди диктували (на Windows — з .exe); немає — пунктирний квадрат, як «app.dashed» на Mac.
pub fn entry_icon(ui: &Ui, rect: Rect, bundle: Option<&str>) {
    if let Some(tex) = bundle.and_then(|b| crate::icons::app_icon(ui.ctx(), b)) {
        ui.painter().image(tex, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        return;
    }
    let s = rect.width();
    let w = (s * 0.075).max(1.1);
    let r = rect.shrink(s * 0.06 + w / 2.0);
    let rad = r.width() * 0.24;
    let side = r.width() - 2.0 * rad;
    let tail = side * 0.2;
    let dash = side * 0.24;
    let stroke = Stroke::new(w, Palette::ASH);
    let p = ui.painter();
    let corners = [
        (pos2(r.left() + rad, r.top() + rad), 180.0f32),
        (pos2(r.right() - rad, r.top() + rad), 270.0),
        (pos2(r.right() - rad, r.bottom() - rad), 0.0),
        (pos2(r.left() + rad, r.bottom() - rad), 90.0),
    ];
    for (c, a0) in corners {
        let mut pts = Vec::new();
        let tangent = |a: f32| vec2(-a.sin(), a.cos());
        let a_start = a0.to_radians();
        let a_end = (a0 + 90.0).to_radians();
        let start = c + vec2(a_start.cos(), a_start.sin()) * rad;
        pts.push(start - tangent(a_start) * tail);
        for k in 0..=8 {
            let a = (a0 + 90.0 * k as f32 / 8.0).to_radians();
            pts.push(c + vec2(a.cos(), a.sin()) * rad);
        }
        let end = c + vec2(a_end.cos(), a_end.sin()) * rad;
        pts.push(end + tangent(a_end) * tail);
        p.add(Shape::line(pts, stroke));
    }
    let mid = r.center();
    let h = dash / 2.0;
    for (a, b) in [
        (pos2(mid.x - h, r.top()), pos2(mid.x + h, r.top())),
        (pos2(mid.x - h, r.bottom()), pos2(mid.x + h, r.bottom())),
        (pos2(r.left(), mid.y - h), pos2(r.left(), mid.y + h)),
        (pos2(r.right(), mid.y - h), pos2(r.right(), mid.y + h)),
    ] {
        p.line_segment([a, b], stroke);
    }
}

/// Клавіша-підказка з підписом у рядку (низ вікна). Повертає праву межу.
pub fn key_hint(ui: &mut Ui, pos: Pos2, key: &str, label: &str, gap: f32) -> f32 {
    let kw = text_width(ui, key, &font_semi(10.5)) + 12.0;
    let kr = Rect::from_min_size(pos2(pos.x, pos.y - 9.0), vec2(kw, 18.0));
    keycap(&mut ui.new_child(UiBuilder::new().max_rect(kr)), key);
    let f = font(11.5);
    let lw = text_width(ui, label, &f);
    ui.painter().text(pos2(kr.right() + gap, pos.y), Align2::LEFT_CENTER, label, f, Palette::ASH);
    kr.right() + gap + lw
}

fn paint_galley(ui: &Ui, pos: Pos2, g: Arc<Galley>, color: Color32) {
    ui.painter().galley(pos, g, color);
}

/// Висота рядка шрифту в egui.
fn row_height(ui: &Ui, f: &FontId) -> f32 {
    ui.fonts_mut(|fo| fo.row_height(f))
}

/// Скільки додати до рядка egui (`wrapped(.., line_gap)`), щоб крок рядків був як у SwiftUI:
/// висота рядка Mac-шрифту + lineSpacing.
fn gap_for_pitch(ui: &Ui, f: &FontId, spacing: f32) -> f32 {
    lh(f.size) + spacing - row_height(ui, f)
}

// MARK: - Вікно

#[allow(clippy::too_many_arguments)]
pub fn history_ui(
    ui: &mut Ui,
    store: &HistoryStore,
    st: &mut HistoryState,
    waves: &Waveforms,
    play: PlaybackInfo,
    trigger_title: &str,
    snapshot: bool,
    out: &mut Vec<HistoryAction>,
) {
    install_title_font(ui.ctx());
    waves.attach(ui.ctx());
    let full = ui.max_rect();
    studio_backdrop(ui, full);
    let list = visible_entries(store, st);
    let selected = list.iter().find(|e| Some(&e.id) == st.selected_id.as_ref()).or(list.first()).copied();
    let side = Rect::from_min_size(full.min, vec2(SIDEBAR_WIDTH, full.height()));
    let detail = Rect::from_min_max(pos2(side.right(), full.top()), full.max);
    sidebar(ui, side, store, st, waves, &list, selected.map(|e| e.id.as_str()), trigger_title, snapshot, out);
    let is_empty = store.entries.iter().all(|e| e.status == EntryStatus::Discarded);
    match selected {
        Some(e) => detail_pane(ui, detail, e, st, waves, play, snapshot, out),
        None => empty_studio(ui, detail, trigger_title, is_empty),
    }
    toast(ui, detail, st, snapshot);
}

// MARK: - Ліва панель: стрічка часу

/// «Сьогодні 8 диктовок, 339 слів і 4 хв голосу.»
fn summary(store: &HistoryStore, trigger_title: &str) -> String {
    let today_date = voice_core::time::now().date_naive();
    let today: Vec<&Entry> = store
        .entries
        .iter()
        .filter(|e| e.status != EntryStatus::Discarded && e.ts.date_naive() == today_date)
        .collect();
    if today.is_empty() {
        return format!("Сьогодні ще нічого. Двічі натисни {trigger_title} і говори.");
    }
    let n = today.len() as i64;
    let w: i64 = today.iter().map(|e| e.words() as i64).sum();
    let s: f64 = today.iter().map(|e| e.audio_s).sum();
    let nb = '\u{a0}'; // число не відривається від слова
    let voice = if s < 60.0 { format!("{}{nb}с голосу", s as i64) } else { format!("{}{nb}хв голосу", (s / 60.0).round() as i64) };
    let words = words_text(w).replace(" слов", &format!("{nb}слов")).replace(" слів", &format!("{nb}слів"));
    format!("Сьогодні {n}{nb}{}, {words} і {voice}.", ua_plural(n, "диктовка", "диктовки", "диктовок"))
}

#[allow(clippy::too_many_arguments)]
fn sidebar(
    ui: &mut Ui,
    rect: Rect,
    store: &HistoryStore,
    st: &mut HistoryState,
    waves: &Waveforms,
    list: &[&Entry],
    selected_id: Option<&str>,
    trigger_title: &str,
    snapshot: bool,
    out: &mut Vec<HistoryAction>,
) {
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::ZERO, Palette::SMOKE2);
    p.rect_filled(
        Rect::from_min_max(pos2(rect.right() - 1.0, rect.top()), rect.max),
        CornerRadius::ZERO,
        op(Palette::PAPER, 0.06),
    );
    let x0 = rect.left() + 22.0;
    // на Mac тут місце під кнопки вікна (вікно без рамки); на Windows є звичайний заголовок — відступ менший
    let mut y = rect.top() + if cfg!(windows) { 22.0 } else { 46.0 };
    // закрити вікно і повернутися в панель Voice
    let br = Rect::from_min_size(pos2(x0, y), vec2(140.0, 26.0));
    if back_button(&mut ui.new_child(UiBuilder::new().max_rect(br))).clicked() {
        out.push(HistoryAction::Back);
    }
    y += 26.0 + 6.0 + 4.0;
    p.text(pos2(x0, y + lh(30.0) / 2.0), Align2::LEFT_CENTER, "Історія", font_title(ui, 30.0), Palette::PAPER);
    y += lh(30.0) + 6.0;
    let g = wrapped(ui, &summary(store, trigger_title), font(12.5), Palette::ASH, rect.width() - 44.0, 4, 0.0);
    let slot = g.rows.len().max(1) as f32 * lh(12.5);
    let gy = y + (slot - g.size().y) / 2.0;
    paint_galley(ui, pos2(x0, gy), g, Palette::ASH);
    y += slot + 18.0;
    search_field(ui, Rect::from_min_size(pos2(rect.left() + 18.0, y), vec2(rect.width() - 36.0, 32.0)), st, snapshot);
    y += 32.0 + 10.0;
    let all = store.entries.iter().filter(|e| e.status != EntryStatus::Discarded).count();
    let failed = store.entries.iter().filter(|e| e.status == EntryStatus::Failed).count();
    filter_switch(ui, Rect::from_min_size(pos2(rect.left() + 18.0, y), vec2(rect.width() - 36.0, 26.0)), st, all, failed);
    y += 26.0 + 6.0;
    let keys_h = 12.0 + 18.0 + 6.0 + 18.0 + 12.0;
    let keys_top = rect.bottom() - keys_h;
    let list_rect = Rect::from_min_max(pos2(rect.left(), y), pos2(rect.right() - 1.0, keys_top));
    take_list(ui, list_rect, list, st, waves, selected_id, snapshot, out);
    // підказка клавіш
    p.rect_filled(
        Rect::from_min_size(pos2(rect.left(), keys_top), vec2(rect.width() - 1.0, 1.0)),
        CornerRadius::ZERO,
        op(Palette::PAPER, 0.06),
    );
    let mut ky = keys_top + 12.0 + 9.0;
    for (k, label) in [("Ctrl+Alt+V", "вставити останнє будь-де"), ("Ctrl+Alt+C", "скопіювати останнє")] {
        key_hint(ui, pos2(x0, ky), k, label, 8.0);
        ky += 18.0 + 6.0;
    }
}

fn search_field(ui: &mut Ui, r: Rect, st: &mut HistoryState, snapshot: bool) {
    let id = search_id();
    let focused = !snapshot && ui.ctx().memory(|m| m.has_focus(id));
    let p = ui.painter().clone();
    p.rect_filled(r, CornerRadius::same(9), op(Palette::SMOKE, 0.7));
    let border = if focused { op(Palette::AMBER, 0.6) } else { op(Palette::PAPER, 0.08) };
    p.rect_stroke(r, CornerRadius::same(9), Stroke::new(1.0, border), StrokeKind::Inside);
    let cy = r.center().y;
    let fi = font_icon_bold(12.5);
    let iw = text_width(ui, ph::MAGNIFYING_GLASS, &fi);
    p.text(pos2(r.left() + 11.0, cy), Align2::LEFT_CENTER, ph::MAGNIFYING_GLASS, fi, Palette::ASH);
    let tx = r.left() + 11.0 + iw + 7.0;
    if snapshot {
        p.text(pos2(tx, cy), Align2::LEFT_CENTER, "Знайти в диктовках", font(13.0), op(Palette::ASH, 0.8));
        return;
    }
    let clear_w = if st.query.is_empty() { 0.0 } else { 16.0 + 7.0 };
    let fe = font(13.0);
    let eh = row_height(ui, &fe);
    let er = Rect::from_min_max(pos2(tx, cy - eh / 2.0), pos2(r.right() - 11.0 - clear_w, cy + eh / 2.0));
    let mut cu = ui.new_child(UiBuilder::new().max_rect(er).layout(Layout::top_down(Align::Min)));
    cu.spacing_mut().interact_size.y = eh;
    let edit = egui::TextEdit::singleline(&mut st.query)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(fe)
        .text_color(Palette::PAPER)
        .hint_text(egui::RichText::new("Знайти в диктовках").color(op(Palette::ASH, 0.8)))
        .desired_width(er.width())
        .margin(vec2(0.0, 0.0));
    let resp = cu.add(edit);
    if st.focus_search {
        resp.request_focus();
        st.focus_search = false;
    }
    if !st.query.is_empty() {
        let cr = Rect::from_center_size(pos2(r.right() - 11.0 - 8.0, cy), vec2(16.0, 16.0));
        let resp = ui.interact(cr, id.with("clear"), Sense::click());
        let h = hover_t(ui, &resp);
        ui.painter().text(cr.center(), Align2::CENTER_CENTER, phf::X_CIRCLE, font_icon_fill(14.0), op(Palette::ASH, 0.8 + 0.2 * h));
        if resp.on_hover_text("Очистити пошук").clicked() {
            st.query.clear();
        }
    }
}

/// Перемикач «Усі / Не розпізнались»: бурштинова плашка перебігає під обраний.
fn filter_switch(ui: &mut Ui, r: Rect, st: &mut HistoryState, all: usize, failed: usize) {
    let ft = font_semi(12.0);
    let fc = font_semi(11.5);
    let mut items = vec![("Усі", all, false)];
    if failed > 0 || st.only_failed {
        items.push(("Не розпізнались", failed, true));
    }
    let mut x = r.left();
    let mut cells = Vec::new();
    for (title, n, only) in items {
        let count = n.to_string();
        let tw = text_width(ui, title, &ft);
        let cw = text_width(ui, &count, &fc);
        let w = 11.0 + tw + 6.0 + cw + 11.0;
        cells.push((Rect::from_min_size(pos2(x, r.top()), vec2(w, r.height())), title, count, tw, only));
        x += w + 2.0;
    }
    if let Some(sel) = cells.iter().find(|c| c.4 == st.only_failed) {
        let t = if st.reduce_motion { 0.0 } else { 0.25 };
        let px = ui.ctx().animate_value_with_time(Id::unique("voice-filter-x"), sel.0.left(), t);
        let pw = ui.ctx().animate_value_with_time(Id::unique("voice-filter-w"), sel.0.width(), t);
        let pill = Rect::from_min_size(pos2(px, r.top()), vec2(pw, r.height()));
        ui.painter().rect_filled(pill, CornerRadius::from(r.height() / 2.0), Palette::AMBER);
    }
    for (cell, title, count, tw, only) in cells {
        let resp = ui.interact(cell, Id::unique(("voice-filter", only)), Sense::click());
        let on = only == st.only_failed;
        let c = if on { Palette::SMOKE } else { Palette::ASH };
        let p = ui.painter();
        p.text(pos2(cell.left() + 11.0, cell.center().y), Align2::LEFT_CENTER, title, ft.clone(), c);
        p.text(pos2(cell.left() + 11.0 + tw + 6.0, cell.center().y), Align2::LEFT_CENTER, count, fc.clone(), op(c, 0.7));
        if resp.clicked() && !on {
            st.only_failed = only;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn take_list(
    ui: &mut Ui,
    rect: Rect,
    list: &[&Entry],
    st: &mut HistoryState,
    waves: &Waveforms,
    selected_id: Option<&str>,
    snapshot: bool,
    out: &mut Vec<HistoryAction>,
) {
    if list.is_empty() {
        let t = if st.query.trim().is_empty() {
            if st.only_failed { "Нерозпізнаних записів немає.".to_string() } else { "Поки що порожньо.".to_string() }
        } else {
            format!("За «{}» нічого не знайшлося.", st.query)
        };
        let g = wrapped(ui, &t, font(13.0), Palette::ASH, rect.width() - 44.0, 3, 0.0);
        paint_galley(ui, pos2(rect.left() + 22.0, rect.top() + 18.0 + (lh(13.0) - g.rows[0].size.y) / 2.0), g, Palette::ASH);
        return;
    }
    // дні: «Сьогодні», «Вчора», «Середа, 3 грудня»
    let mut sections: Vec<(String, Vec<&Entry>)> = Vec::new();
    for e in list {
        let day = e.ts.date_naive();
        match sections.last_mut() {
            Some((_, items)) if items[0].ts.date_naive() == day => items.push(e),
            _ => sections.push((day_title(&e.ts), vec![e])),
        }
    }
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    let mut rows = |ui: &mut Ui| {
        for (title, items) in &sections {
            day_header(ui, title);
            for (i, e) in items.iter().enumerate() {
                let sel = selected_id == Some(e.id.as_str());
                let peaks = waves.get(e);
                let busy = st.retrying.contains(&e.id) || e.busy();
                let resp = take_row(ui, e, sel, peaks.as_deref(), busy, i == items.len() - 1);
                if resp.clicked() {
                    st.select(Some(e.id.clone()));
                    // рядок і так під курсором; прокрутка зараз збила б подвійний клік
                    st.scroll_to_selected = false;
                }
                if resp.double_clicked() && e.has_text() {
                    out.push(HistoryAction::Copy(e.id.clone()));
                }
                if sel && st.scroll_to_selected {
                    resp.scroll_to_me(None);
                }
            }
        }
    };
    if snapshot {
        rows(&mut child);
    } else {
        egui::ScrollArea::vertical()
            .id_salt("voice-history-takes")
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                rows(ui);
                ui.add_space(14.0);
            });
    }
    st.scroll_to_selected = false;
}

fn day_header(ui: &mut Ui, title: &str) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 14.0 + lh(14.0) + 4.0), Sense::hover());
    let x = r.left() + 10.0 + 12.0;
    let cy = r.top() + 14.0 + lh(14.0) / 2.0;
    let tr = ui.painter().text(pos2(x, cy), Align2::LEFT_CENTER, title, font_title(ui, 14.0), op(Palette::PAPER, 0.82));
    let line = Rect::from_min_max(pos2(tr.right() + 10.0, cy - 0.5), pos2(r.right() - 10.0 - 4.0, cy + 0.5));
    if line.width() > 0.0 {
        ui.painter().rect_filled(line, CornerRadius::ZERO, op(Palette::PAPER, 0.07));
    }
}

fn status_line(e: &Entry) -> String {
    match e.status {
        EntryStatus::Recording => "Іде запис…".into(),
        EntryStatus::Transcribing => "Розпізнаю…".into(),
        EntryStatus::Failed => format!("Не розпізналось: {}", e.error.as_deref().unwrap_or("невідома причина").to_lowercase()),
        EntryStatus::Cancelled => "Скасовано, звук збережено".into(),
        EntryStatus::Empty => "Тиша — слів не почуто".into(),
        _ => "Без тексту".into(),
    }
}

/// Рядок стрічки: час, точка на стрічці, програма, тривалість, початок тексту, відбиток голосу.
fn take_row(ui: &mut Ui, e: &Entry, selected: bool, peaks: Option<&[f32]>, busy: bool, last: bool) -> egui::Response {
    let w = ui.available_width();
    let content_w = w - 20.0 - 38.0 - 26.0 - 12.0;
    let (preview, preview_h) = if e.has_text() {
        let t = e.text.as_deref().unwrap_or("").replace('\n', " ");
        let c = op(Palette::PAPER, if selected { 0.95 } else { 0.78 });
        let f = font_serif(13.5);
        let gap = gap_for_pitch(ui, &f, 2.0);
        let g = wrapped(ui, t.trim(), f, c, content_w, 2, gap);
        let n = g.rows.len().max(1) as f32;
        (g, n * lh(13.5) + (n - 1.0) * 2.0)
    } else {
        let failed = e.status == EntryStatus::Failed;
        let f = if failed { font_semi(12.5) } else { font(12.5) };
        let c = if failed { Palette::SIGNAL } else { Palette::ASH };
        (one_line(ui, &status_line(e), f, c, content_w), lh(12.5))
    };
    let h = 9.0 + 15.0 + 6.0 + preview_h + 6.0 + 14.0 + 12.0;
    let (outer, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let rect = outer.shrink2(vec2(10.0, 0.0));
    let resp = ui.interact(rect, Id::unique(("voice-take", &e.id)), Sense::click());
    let hover = hover_t(ui, &resp);
    let p = ui.painter().clone();
    if selected {
        gradient_rect(ui, rect, 12.0, "take-selected", &[op(Palette::AMBER, 0.17), op(Palette::AMBER, 0.04)], true);
        p.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, op(Palette::AMBER, 0.22)), StrokeKind::Inside);
    } else if hover > 0.0 {
        p.rect_filled(rect, CornerRadius::same(12), op(Palette::PAPER, 0.035 * hover));
    }
    let top = rect.top();
    // час
    let tc = if selected { Palette::FILAMENT } else { Palette::ASH };
    p.text(pos2(rect.left() + 38.0, top + 11.0 + lh(11.5) / 2.0), Align2::RIGHT_CENTER, e.ts.format("%H:%M").to_string(), font(11.5), tc);
    // стрічка часу з точкою
    let rx = rect.left() + 38.0 + 13.0;
    let line_c = op(Palette::PAPER, 0.08);
    p.rect_filled(Rect::from_min_max(pos2(rx - 0.5, top), pos2(rx + 0.5, top + 11.0)), CornerRadius::ZERO, line_c);
    if !last {
        p.rect_filled(Rect::from_min_max(pos2(rx - 0.5, top + 25.0), pos2(rx + 0.5, rect.bottom())), CornerRadius::ZERO, line_c);
    }
    rail_node(ui, pos2(rx, top + 18.0), e.status, selected, busy);
    // програма і тривалість
    let cx = rect.left() + 38.0 + 26.0;
    let cr = rect.right() - 12.0;
    let hy = top + 9.0 + 7.5;
    entry_icon(ui, Rect::from_min_size(pos2(cx, hy - 7.0), vec2(14.0, 14.0)), e.app_bundle.as_deref());
    let dur = clock(e.audio_s.round());
    let fd = font(11.0);
    let dw = text_width(ui, &dur, &fd);
    p.text(pos2(cr, hy), Align2::RIGHT_CENTER, &dur, fd, Palette::ASH);
    let name = e.app_name.as_deref().unwrap_or("Невідома програма");
    let g = one_line(ui, name, font_semi(12.0), op(Palette::PAPER, 0.9), (cr - dw - 4.0) - (cx + 20.0));
    let gh = g.size().y;
    p.galley(pos2(cx + 20.0, hy - gh / 2.0), g, Palette::PAPER);
    // текст або що сталося
    let py = top + 9.0 + 15.0 + 6.0;
    // текст: egui ставить літери посередині збільшеного рядка — галерея на півпроміжку вище;
    // напис стану — звичайний рядок, центруємо його шрифт у рядку Mac
    let dy = if e.has_text() { -1.0 } else { (lh(12.5) - row_height(ui, &font(12.5))) / 2.0 };
    p.galley(pos2(cx, py + dy), preview, Palette::PAPER);
    // відбиток голосу
    let wy = py + preview_h + 6.0;
    mini_wave(ui, Rect::from_min_max(pos2(cx, wy), pos2(cr, wy + 14.0)), peaks, selected);
    resp
}

/// Точка на стрічці: заповнена бурштинова — вставлено, кільце — є текст, але не вставлено,
/// червона — не розпізналось, сіра — скасовано чи тиша, жива — запис або розпізнавання.
fn rail_node(ui: &Ui, c: Pos2, status: EntryStatus, selected: bool, busy: bool) {
    let d = if selected { 11.0 } else { 9.0 };
    let r = d / 2.0;
    let p = ui.painter();
    if busy {
        p.circle_filled(c, 7.0, Palette::SMOKE2);
        spinner(ui, c, 10.0, Palette::AMBER);
        return;
    }
    let ring = |tint: Color32| {
        p.circle_filled(c, r, Palette::SMOKE2);
        p.circle_stroke(c, r - 0.8, Stroke::new(1.6, tint));
    };
    match status {
        EntryStatus::Pasted => {
            if selected {
                soft_shadow(ui, Rect::from_center_size(c, vec2(d, d)), r, op(Palette::AMBER, 0.8), 6.0, Vec2::ZERO);
            }
            ui.painter().circle_filled(c, r, Palette::AMBER);
        }
        EntryStatus::Copied | EntryStatus::Ready => ring(Palette::AMBER),
        EntryStatus::Failed => {
            if selected {
                soft_shadow(ui, Rect::from_center_size(c, vec2(d, d)), r, op(Palette::SIGNAL, 0.7), 6.0, Vec2::ZERO);
            }
            ui.painter().circle_filled(c, r, Palette::SIGNAL);
        }
        EntryStatus::Recording => pulse_dot(ui, c, Palette::AMBER),
        _ => ring(Palette::DIM),
    }
}

/// Найгучніше місце відрізка i з n у обрисі.
fn peak_at(p: &[f32], i: usize, n: usize) -> f32 {
    let a = i * p.len() / n;
    let z = (a + 1).max((i + 1) * p.len() / n).min(p.len());
    p[a.min(p.len() - 1)..z.max(a.min(p.len() - 1) + 1)].iter().cloned().fold(0.0, f32::max)
}

fn mini_wave(ui: &Ui, rect: Rect, peaks: Option<&[f32]>, active: bool) {
    let (step, bw) = (3.5, 2.0);
    let n = ((rect.width() / step) as usize).max(1);
    let mid = rect.center().y;
    let peaks = peaks.filter(|p| !p.is_empty());
    let p = ui.painter();
    for i in 0..n {
        let x = rect.left() + i as f32 * step;
        let v = peaks.map(|pk| peak_at(pk, i, n)).unwrap_or(0.0);
        let h = (v * rect.height()).max(2.0);
        let col = if active {
            glow_color(0.3 + 0.7 * v as f64)
        } else {
            op(Palette::ASH, if peaks.is_none() { 0.25 } else { 0.45 })
        };
        p.rect_filled(Rect::from_min_size(pos2(x, mid - h / 2.0), vec2(bw, h)), CornerRadius::same(1), col);
    }
}

// MARK: - Права панель: обрана диктовка

fn headline(e: &Entry) -> String {
    let app = e.app_name.as_deref().unwrap_or("програму");
    match e.status {
        EntryStatus::Pasted => format!("Вставлено в «{app}»"),
        EntryStatus::Copied => "Скопійовано в буфер".into(),
        EntryStatus::Ready => "Розпізнано пізніше, коли з'явився зв'язок".into(),
        EntryStatus::Failed => format!("Не розпізналось: {}", e.error.as_deref().unwrap_or("невідома причина").to_lowercase()),
        EntryStatus::Empty => "Тиша — слів не почуто".into(),
        EntryStatus::Cancelled => "Скасовано".into(),
        EntryStatus::Recording => "Іде запис…".into(),
        EntryStatus::Transcribing => "Розпізнаю…".into(),
        EntryStatus::Discarded => "Відкинуто".into(),
    }
}

fn explain(e: &Entry) -> (&'static str, String) {
    match e.status {
        EntryStatus::Failed => {
            let auto = if e.retryable { " Коли з'явиться зв'язок, Voice спробує сам." } else { "" };
            ("Текст не вийшов, але звук на місці.", format!("Натисни «Спробувати ще», щоб розпізнати запис знову.{auto}"))
        }
        EntryStatus::Cancelled => (
            "Ти скасував цей запис.",
            if e.has_audio() { "Звук збережено — його можна розпізнати." } else { "Звуку не збереглося." }.into(),
        ),
        EntryStatus::Empty => (
            "У цьому записі тиша.",
            "Мікрофон нічого не почув — перевір, чи правильний вибрано в налаштуваннях звуку.".into(),
        ),
        EntryStatus::Recording => ("Слухаю…", "Натисни правий Shift ще раз, щоб закінчити.".into()),
        EntryStatus::Transcribing => ("Перетворюю голос на текст…", "Зазвичай це 2–5 секунд.".into()),
        _ => ("Тексту немає.", String::new()),
    }
}

fn facts(e: &Entry) -> String {
    let mut s = format!("{}, {} с голосу.", words_text(e.words() as i64), e.audio_s.round() as i64);
    if let Some(ms) = e.total_ms {
        s += &format!(" Розпізнано за {} с.", ua1(ms as f64 / 1000.0));
    }
    s
}

#[allow(clippy::too_many_arguments)]
fn detail_pane(
    ui: &mut Ui,
    rect: Rect,
    e: &Entry,
    st: &mut HistoryState,
    waves: &Waveforms,
    play: PlaybackInfo,
    snapshot: bool,
    out: &mut Vec<HistoryAction>,
) {
    let x0 = rect.left() + 34.0;
    let x1 = rect.right() - 34.0;
    // шапка: значок програми, що сталося, коли
    let top = rect.top() + 44.0;
    let head_h = lh(15.0) + 3.0 + lh(12.5);
    entry_icon(ui, Rect::from_min_size(pos2(x0, top + (head_h - 30.0) / 2.0), vec2(30.0, 30.0)), e.app_bundle.as_deref());
    let hc = if e.status == EntryStatus::Failed { Palette::SIGNAL } else { Palette::PAPER };
    let g = one_line(ui, &headline(e), font_semi(15.0), hc, x1 - x0 - 42.0);
    let gh = g.size().y;
    ui.painter().galley(pos2(x0 + 42.0, top + lh(15.0) / 2.0 - gh / 2.0), g, hc);
    ui.painter().text(
        pos2(x0 + 42.0, top + lh(15.0) + 3.0 + lh(12.5) / 2.0),
        Align2::LEFT_CENTER,
        when(&e.ts),
        font(12.5),
        Palette::ASH,
    );
    // пульт програвача
    let deck_rect = Rect::from_min_size(pos2(x0, top + head_h + 18.0), vec2(x1 - x0, 90.0));
    let peaks = waves.get(e);
    deck(ui, deck_rect, e, st, peaks.as_deref(), play, snapshot, out);
    // дії — внизу
    let bar_top = rect.bottom() - 18.0 - 34.0;
    let area = Rect::from_min_max(pos2(x0, deck_rect.bottom() + 22.0), pos2(x1, bar_top - 18.0));
    if e.has_text() {
        transcript(ui, area, e, snapshot);
    } else {
        let (title, note) = explain(e);
        let w = (x1 - x0).min(560.0);
        let g = wrapped(ui, title, font_serif(19.0), op(Palette::PAPER, 0.9), w, 3, 0.0);
        let n = g.rows.len().max(1) as f32;
        let gy = area.top() + (lh(19.0) - g.rows[0].size.y) / 2.0;
        paint_galley(ui, pos2(x0, gy), g, Palette::PAPER);
        if !note.is_empty() {
            let ny = area.top() + n * lh(19.0) + 8.0;
            let g = wrapped(ui, &note, font(13.0), Palette::ASH, w, 4, 0.0);
            let gy = ny + (lh(13.0) - g.rows[0].size.y) / 2.0;
            paint_galley(ui, pos2(x0, gy), g, Palette::ASH);
        }
    }
    action_bar(ui, Rect::from_min_max(pos2(x0, bar_top), pos2(x1, bar_top + 34.0)), e, st, out);
}

/// Пульт програвача: кругла кнопка, велика хвиля (клік чи протяг — перемотати), час.
#[allow(clippy::too_many_arguments)]
fn deck(
    ui: &mut Ui,
    rect: Rect,
    e: &Entry,
    st: &HistoryState,
    peaks: Option<&[f32]>,
    play: PlaybackInfo,
    snapshot: bool,
    out: &mut Vec<HistoryAction>,
) {
    let playing = st.playing_id.as_deref() == Some(e.id.as_str());
    if playing {
        soft_shadow(ui, rect.expand(10.0), 60.0, op(Palette::AMBER, 0.12), 40.0, Vec2::ZERO);
    }
    soft_shadow(ui, rect, 18.0, op(Color32::BLACK, 0.35), 18.0, vec2(0.0, 10.0));
    gradient_rect(ui, rect, 18.0, "deck", &[Palette::DECK, Palette::SMOKE2], false);
    gradient_border(ui, rect, 18.0, op(Palette::PAPER, 0.12), op(Palette::PAPER, 0.03), 1.0);
    let cy = rect.center().y;
    // кнопка
    let enabled = e.has_audio() && !e.busy();
    let pc = pos2(rect.left() + 18.0 + 23.0, cy);
    let pr = Rect::from_center_size(pc, vec2(46.0, 46.0));
    let resp = ui.interact(pr, Id::unique(("voice-play", &e.id)), if enabled { Sense::click() } else { Sense::hover() });
    let h = if enabled { hover_t(ui, &resp) } else { 0.0 };
    let r = 23.0 * (1.0 + 0.05 * h);
    if enabled {
        soft_shadow(ui, Rect::from_center_size(pc, vec2(2.0 * r, 2.0 * r)), r, op(Palette::AMBER, 0.45 + 0.25 * h), 10.0 + 4.0 * h, Vec2::ZERO);
        gradient_circle(ui, pc, r, &[Palette::FILAMENT, Palette::AMBER, Palette::EMBER], vec2(1.0, 1.0));
    } else {
        ui.painter().circle_filled(pc, r, op(Palette::DIM, 0.4));
    }
    let (glyph, dx) = if playing { (phf::PAUSE, 0.0) } else { (phf::PLAY, 1.5) };
    ui.painter().text(pc + vec2(dx, 0.0), Align2::CENTER_CENTER, glyph, font_icon_fill(17.0), Palette::SMOKE);
    let resp = resp.on_hover_text(if playing { "Пауза (пробіл)" } else { "Прослухати (пробіл)" });
    if resp.clicked() {
        out.push(HistoryAction::Play(e.id.clone()));
    }
    // хвиля
    let wave = Rect::from_min_max(pos2(pc.x + 23.0 + 16.0, cy - 29.0), pos2(rect.right() - 18.0 - 40.0 - 14.0, cy + 29.0));
    let animating = !snapshot && !st.reduce_motion && mono_now() - st.selected_at < 0.6;
    let reveal = if snapshot || st.reduce_motion { 1.0 } else { clamp01((mono_now() - st.selected_at) / 0.45) };
    if animating || (playing && !snapshot) {
        ui.ctx().request_repaint();
    }
    let progress = if playing { clamp01(play.progress) } else { 0.0 };
    big_wave(ui, wave, if e.has_audio() { peaks } else { None }, progress, reveal, playing);
    let wr = ui.interact(wave, Id::unique(("voice-seek", &e.id)), if enabled { Sense::click_and_drag() } else { Sense::hover() });
    if enabled && (wr.clicked() || wr.drag_stopped()) {
        if let Some(pos) = wr.interact_pointer_pos().or(ui.ctx().pointer_latest_pos()) {
            out.push(HistoryAction::Seek(e.id.clone(), clamp01(((pos.x - wave.left()) / wave.width().max(1.0)) as f64)));
        }
    }
    if enabled && wr.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    // час
    let tx = rect.right() - 18.0;
    let ft = font(12.0);
    let pos_c = if playing { Palette::FILAMENT } else { Palette::ASH };
    let pos_s = clock(if playing { play.position } else { 0.0 });
    let half = (lh(12.0) + 2.0) / 2.0;
    ui.painter().text(pos2(tx, cy - half), Align2::RIGHT_CENTER, pos_s, ft.clone(), pos_c);
    ui.painter().text(pos2(tx, cy + half), Align2::RIGHT_CENTER, clock(e.audio_s.round()), ft, op(Palette::ASH, 0.7));
}

fn big_wave(ui: &Ui, rect: Rect, peaks: Option<&[f32]>, progress: f64, reveal: f64, playing: bool) {
    let (step, bw) = (4.2, 2.5);
    let n = ((rect.width() / step) as usize).max(1);
    let mid = rect.center().y;
    let play_x = rect.left() + progress as f32 * rect.width();
    let peaks = peaks.filter(|p| !p.is_empty());
    let p = ui.painter();
    for i in 0..n {
        let x = rect.left() + i as f32 * step;
        let v = peaks.map(|pk| peak_at(pk, i, n).max(0.04)).unwrap_or(0.04);
        let u = i as f64 / n as f64;
        let grow = clamp01((reveal * 1.3 - u) * 5.0) as f32;
        let h = (v * rect.height() * grow).max(2.5);
        let played = playing && x < play_x;
        let col = if peaks.is_none() {
            op(Palette::DIM, 0.35)
        } else if played || !playing {
            glow_color(0.25 + 0.75 * v as f64)
        } else {
            op(Palette::PAPER, 0.22)
        };
        p.rect_filled(Rect::from_min_size(pos2(x, mid - h / 2.0), vec2(bw, h)), CornerRadius::from(bw / 2.0), col);
    }
    if playing {
        p.rect_filled(
            Rect::from_min_size(pos2(play_x - 1.0, rect.top()), vec2(2.0, rect.height())),
            CornerRadius::same(1),
            Palette::FILAMENT,
        );
    }
}

/// Лапка “ з градієнтом розжарення (смугами — egui не вміє градієнтний текст).
/// `ink_at` — де лівий верхній край самого знака (як на Mac: врівень із верхом тексту, лівіше на відступ).
fn quote_mark(ui: &Ui, ink_at: Pos2) {
    // Georgia Bold ширша за New York, тож 50 замість 56 — щоб знак був такого ж розміру
    let f = font_title(ui, 50.0);
    let g = ui.painter().layout_no_wrap("\u{201C}".into(), f, Color32::WHITE);
    let Some(row) = g.rows.first() else { return };
    let ink_rel = row.visuals.mesh_bounds.translate(row.pos.to_vec2());
    if !ink_rel.is_positive() {
        return;
    }
    let left_top = ink_at - ink_rel.min.to_vec2();
    let frame = Rect::from_min_size(left_top, g.size());
    let ink = ink_rel.translate(left_top.to_vec2());
    let ppp = ui.ctx().pixels_per_point();
    let band = 2.0 / ppp;
    let mut y = (ink.top() * ppp).floor() / ppp;
    while y < ink.bottom() {
        let t = ((y + band / 2.0 - frame.top()) / frame.height()).clamp(0.0, 1.0);
        let c = sample_gradient(&[Palette::FILAMENT, Palette::AMBER, Palette::EMBER], t);
        let clip = Rect::from_min_max(pos2(ink.left() - 2.0, y), pos2(ink.right() + 2.0, y + band)).intersect(ui.clip_rect());
        if clip.is_positive() {
            ui.painter().with_clip_rect(clip).galley_with_override_text_color(left_top, g.clone(), c);
        }
        y += band;
    }
}

fn transcript(ui: &mut Ui, area: Rect, e: &Entry, snapshot: bool) {
    let text = e.text.as_deref().unwrap_or("").trim().to_string();
    let text_w = (area.width() - 26.0).min(620.0);
    let spacing = 7.0;
    let fs = font_serif(19.0);
    let line_gap = gap_for_pitch(ui, &fs, spacing);
    // egui ставить літери посередині збільшеного рядка (половина проміжку — над ними), тож текст
    // починається на півпроміжку вище за верх блоку, щоб перший рядок був там само, де на Mac
    let lead = -spacing / 2.0;
    let facts_s = facts(e);
    // лапка: на Mac .offset(x: -4, y: -14) — її «чорнило» врівень із верхом тексту, на всю ширину відступу
    let quote_at = |ui: &Ui, block_top: f32| quote_mark(ui, pos2(area.left(), block_top));
    if snapshot {
        let block_top = area.top() + 6.0;
        let row_h = lh(19.0) + spacing;
        let avail = area.height() - 6.0 - 14.0 - lh(12.0) + spacing;
        let rows = ((avail / row_h).floor() as usize).max(1);
        let g = wrapped(ui, &text, fs, Palette::PAPER, text_w, rows, line_gap);
        let n = g.rows.len().max(1) as f32;
        let clip = area.intersect(ui.clip_rect());
        let p = ui.painter().with_clip_rect(clip);
        p.galley(pos2(area.left() + 26.0, block_top + lead), g, Palette::PAPER);
        let fy = block_top + n * row_h - spacing + 14.0;
        p.text(pos2(area.left() + 26.0, fy + lh(12.0) / 2.0), Align2::LEFT_CENTER, &facts_s, font(12.0), Palette::ASH);
        quote_at(ui, block_top);
        return;
    }
    let mut cu = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min)));
    cu.set_clip_rect(area.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical()
        .id_salt(("voice-transcript", &e.id))
        .auto_shrink([false, false])
        .show(&mut cu, |ui| {
            ui.add_space(6.0 + lead);
            let block_top = ui.cursor().top() - lead;
            ui.horizontal(|ui| {
                ui.add_space(26.0);
                ui.vertical(|ui| {
                    ui.set_max_width(text_w);
                    let g = wrapped(ui, &text, fs.clone(), Palette::PAPER, text_w, usize::MAX, line_gap);
                    ui.add(egui::Label::new(egui::WidgetText::from(g)).selectable(true));
                    ui.add_space(14.0 - spacing - lead);
                    let fg = wrapped(ui, &facts_s, font(12.0), Palette::ASH, text_w, 3, 0.0);
                    let (r, _) = ui.allocate_exact_size(vec2(text_w, lh(12.0).max(fg.size().y)), Sense::hover());
                    ui.painter().galley(pos2(r.left(), r.center().y - fg.size().y / 2.0), fg, Palette::ASH);
                    ui.add_space(8.0);
                });
            });
            quote_at(ui, block_top);
        });
}

fn action_bar(ui: &mut Ui, rect: Rect, e: &Entry, st: &HistoryState, out: &mut Vec<HistoryAction>) {
    let retrying = st.retrying.contains(&e.id);
    let mut bu = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
    bu.spacing_mut().item_spacing = vec2(10.0, 0.0);
    let retry_title = if retrying { "Розпізнаю…" } else { "Спробувати ще" };
    if e.has_text() {
        if primary_button(&mut bu, "Копіювати", Some("Ctrl+C"), ph::COPY, 34.0).clicked() {
            out.push(HistoryAction::Copy(e.id.clone()));
        }
    } else if e.has_audio() && matches!(e.status, EntryStatus::Failed | EntryStatus::Cancelled)
        && primary_button(&mut bu, retry_title, None, ph::ARROW_CLOCKWISE, 34.0).clicked()
        && !retrying
    {
        out.push(HistoryAction::Retry(e.id.clone()));
    }
    if e.has_text() && e.has_audio() && !e.busy() {
        let t = if retrying { "Розпізнаю…" } else { "Розпізнати ще раз" };
        if ghost_button(&mut bu, t, ph::ARROW_CLOCKWISE, None, 34.0).clicked() && !retrying {
            out.push(HistoryAction::Retry(e.id.clone()));
        }
    }
    if e.has_audio() && !e.busy() && ghost_button(&mut bu, "Показати файл", ph::FOLDER, None, 34.0).clicked() {
        out.push(HistoryAction::Reveal(e.id.clone()));
    }
}

/// Порожньо: хвиля-знак і підказка.
fn empty_studio(ui: &Ui, rect: Rect, trigger_title: &str, is_empty: bool) {
    let total = 52.0 + 16.0 + lh(24.0) + if is_empty { 16.0 + lh(13.5) } else { 0.0 };
    let mut y = rect.center().y - total / 2.0;
    let cx = rect.center().x;
    // знак: дев'ять капсул, як WaveGlyph(animated: false)
    let t = 0.6f64;
    let p = ui.painter();
    let gx = cx - (9.0 * 5.0 + 8.0 * 5.0) / 2.0;
    for i in 0..9 {
        let shape = 1.0 - (i as f64 - 4.0).abs() / 6.0;
        let h = 0.22 + 0.78 * (0.5 + 0.5 * (t * 2.4 - i as f64 * 0.6).sin()) * shape;
        let bh = 52.0 * h as f32;
        let r = Rect::from_min_size(pos2(gx + i as f32 * 10.0, y + 26.0 - bh / 2.0), vec2(5.0, bh));
        p.rect_filled(r, CornerRadius::same(2), glow_color(i as f64 / 8.0));
    }
    y += 52.0 + 16.0;
    let title = if is_empty { "Тут будуть твої диктовки" } else { "Обери диктовку ліворуч" };
    p.text(pos2(cx, y + lh(24.0) / 2.0), Align2::CENTER_CENTER, title, font_title(ui, 24.0), Palette::PAPER);
    y += lh(24.0) + 16.0;
    if is_empty {
        let s = format!("Двічі натисни {trigger_title}, говори, а тоді натисни його ще раз.");
        p.text(pos2(cx, y + lh(13.5) / 2.0), Align2::CENTER_CENTER, s, font(13.5), Palette::ASH);
    }
}

/// «✓ Скопійовано» угорі правої панелі: з'їжджає згори, за 1,4 с зникає.
fn toast(ui: &Ui, detail: Rect, st: &mut HistoryState, snapshot: bool) {
    let Some(text) = st.toast.clone() else { return };
    let (alpha, dy) = if snapshot {
        (1.0f32, 0.0f32)
    } else {
        let age = mono_now() - st.toast_at;
        if age > 1.4 + 0.25 {
            st.toast = None;
            return;
        }
        ui.ctx().request_repaint();
        let k = clamp01(age / 0.32);
        let ease = 1.0 - (-7.0 * k).exp() * (8.0 * k).cos(); // пружина з невеликим перельотом
        let fade = 1.0 - clamp01((age - 1.4) / 0.25);
        let appear = if st.reduce_motion { 1.0 } else { ease };
        ((k.min(fade)) as f32, (-(1.0 - appear) * 46.0) as f32)
    };
    let fi = font_icon_bold(12.5);
    let ft = font_semi(13.0);
    let iw = text_width(ui, ph::CHECK, &fi);
    let tw = text_width(ui, &text, &ft);
    let w = 16.0 + iw + 8.0 + tw + 16.0;
    let r = Rect::from_min_size(pos2(detail.center().x - w / 2.0, detail.top() + 10.0 + dy), vec2(w, 36.0));
    soft_shadow(ui, r, 18.0, op(Color32::BLACK, 0.4 * alpha), 16.0, vec2(0.0, 6.0));
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(18), op(Palette::SMOKE2, alpha));
    p.rect_stroke(r, CornerRadius::same(18), Stroke::new(1.0, op(Palette::AMBER, 0.45 * alpha)), StrokeKind::Inside);
    p.text(pos2(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, ph::CHECK, fi, op(Palette::AMBER, alpha));
    p.text(pos2(r.left() + 16.0 + iw + 8.0, r.center().y), Align2::LEFT_CENTER, text, ft, op(Palette::PAPER, alpha));
}

// MARK: - Клавіші

/// ↑↓ — інша диктовка, Enter — копіювати, пробіл — слухати, Ctrl+C — копіювати (виділене або всю), Ctrl+F — пошук.
/// Викликати щокадру перед `history_ui`, поки вікно в фокусі. Esc обробляє власник вікна.
pub fn history_keys(ctx: &egui::Context, store: &HistoryStore, st: &mut HistoryState, out: &mut Vec<HistoryAction>) {
    use egui::{Event, Key, Modifiers};
    let search = search_id();
    let editing = ctx.memory(|m| m.has_focus(search)) || ctx.egui_wants_keyboard_input();
    let (down, up, enter, space, find, copy) = ctx.input_mut(|i| {
        let down = i.consume_key(Modifiers::NONE, Key::ArrowDown);
        let up = i.consume_key(Modifiers::NONE, Key::ArrowUp);
        // у пошуку Enter просто знімає з нього курсор (так робить саме поле)
        let enter = !editing && i.consume_key(Modifiers::NONE, Key::Enter);
        let space = !editing && i.consume_key(Modifiers::NONE, Key::Space);
        let find = i.consume_key(Modifiers::COMMAND, Key::F);
        // Ctrl+C приходить як Event::Copy; не забираємо його — виділений текст копіює сам egui
        let copy = !editing
            && (i.events.iter().any(|e| matches!(e, Event::Copy)) || i.consume_key(Modifiers::COMMAND, Key::C));
        (down, up, enter, space, find, copy)
    });
    if down || up {
        if editing {
            ctx.memory_mut(|m| m.surrender_focus(search));
        }
        st.move_selection(store, if down { 1 } else { -1 });
    }
    let selected = st.selected(store).map(|e| (e.id.clone(), e.has_text(), e.has_audio() && !e.busy()));
    if enter {
        if let Some((id, true, _)) = &selected {
            out.push(HistoryAction::Copy(id.clone()));
        }
    }
    if space {
        if let Some((id, _, can_play)) = &selected {
            if *can_play || st.playing_id.as_ref() == Some(id) {
                out.push(HistoryAction::Play(id.clone()));
            }
        }
    }
    if copy {
        let has_selection = ctx
            .plugin_opt::<egui::text_selection::LabelSelectionState>()
            .is_some_and(|p| p.lock().has_selection());
        if has_selection {
            st.flash("Скопійовано виділене");
        } else if let Some((id, true, _)) = &selected {
            out.push(HistoryAction::Copy(id.clone()));
        }
    }
    if find {
        st.focus_search = true;
    }
}
