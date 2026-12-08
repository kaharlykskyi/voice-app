//! Стан смужки й усе, що від часу: поява/зникнення, ширина-пружина, згладжена гучність, стрічка спектра.
//! Порт `BarModel`, `LevelHistory`, `SpectrumTape` з Bar.swift. Годинника всередині нема: час (секунди, f64,
//! монотонний — будь-який, аби один для всього) передає програма.
use crate::palette::{clamp01, colors, ease_out, spring_ease, Rgb};
use crate::text::{Fonts, Weight};
use std::sync::Arc;

/// Смуг у спектрі (100 Гц … 7 кГц, як `SpectrumAnalyzer.bands`).
pub const BANDS: usize = 28;
/// Висота капсули, pt.
pub const CAPSULE_H: f32 = 40.0;
/// Розмір панелі смужки на Mac, pt (капсула + місце для тіні й пружини).
pub const PANEL_SIZE: (f32, f32) = (460.0, 96.0);
/// Від низу панелі до низу капсули, pt (і від краю екрана до капсули: вгорі — від верху, у кутку — і збоку).
pub const CAPSULE_BOTTOM: f32 = 24.0;
/// У кутку: від бічного краю панелі до капсули, pt (місце для тіні).
pub const CAPSULE_SIDE: f32 = 20.0;

/// Підпис стану «вставлено».
pub const DONE_TITLE: &str = "Вставлено";
/// Підпис стану «розпізнаю» (крапки дописуються самі).
pub const TRANSCRIBING_TITLE: &str = "Розпізнаю";

/// Кегль підписів (напівжирний) і подробиць (звичайний), pt.
pub const TEXT_SIZE: f32 = 13.0;
/// Кегль часу запису, pt.
pub const TIMER_SIZE: f32 = 12.5;

/// Вигляд смужки під час запису.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum BarStyle {
    /// стрічка спектра голосу, як у звуковому редакторі
    Spectrum,
    /// пагорби голосу пливуть справа наліво
    #[default]
    Tape,
    /// три лінії
    Wave,
}

impl BarStyle {
    pub const ALL: [BarStyle; 3] = [BarStyle::Spectrum, BarStyle::Tape, BarStyle::Wave];

    /// Назва в налаштуваннях (як `rawValue` у Swift).
    pub fn as_str(self) -> &'static str {
        match self {
            BarStyle::Spectrum => "spectrum",
            BarStyle::Tape => "tape",
            BarStyle::Wave => "wave",
        }
    }

    pub fn parse(s: &str) -> Option<BarStyle> {
        BarStyle::ALL.into_iter().find(|v| v.as_str() == s)
    }

    pub fn title(self) -> &'static str {
        match self {
            BarStyle::Spectrum => "Спектр",
            BarStyle::Tape => "Стрічка",
            BarStyle::Wave => "Хвиля",
        }
    }

    pub fn recording_width(self) -> f32 {
        252.0
    }
}

/// Де на екрані з'являється смужка (як `BarPlace` у Bar.swift): вгорі чи внизу, ліворуч, посередині чи праворуч.
/// Типово внизу посередині. У settings.json — "bar_position".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum BarPlace {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    #[default]
    BottomCenter,
    BottomRight,
}

impl BarPlace {
    /// Порядок вибору в налаштуваннях: спершу верхній ряд, потім нижній.
    pub const ALL: [BarPlace; 6] = [
        BarPlace::TopLeft,
        BarPlace::TopCenter,
        BarPlace::TopRight,
        BarPlace::BottomLeft,
        BarPlace::BottomCenter,
        BarPlace::BottomRight,
    ];

    /// Назва в settings.json (як `rawValue` у Swift).
    pub fn as_str(self) -> &'static str {
        match self {
            BarPlace::TopLeft => "top_left",
            BarPlace::TopCenter => "top_center",
            BarPlace::TopRight => "top_right",
            BarPlace::BottomLeft => "bottom_left",
            BarPlace::BottomCenter => "bottom_center",
            BarPlace::BottomRight => "bottom_right",
        }
    }

    pub fn parse(s: &str) -> Option<BarPlace> {
        BarPlace::ALL.into_iter().find(|v| v.as_str() == s)
    }

    /// Українською — показується через переклад.
    pub fn title(self) -> &'static str {
        match self {
            BarPlace::TopLeft => "Вгорі ліворуч",
            BarPlace::TopCenter => "Вгорі посередині",
            BarPlace::TopRight => "Вгорі праворуч",
            BarPlace::BottomLeft => "Внизу ліворуч",
            BarPlace::BottomCenter => "Внизу посередині",
            BarPlace::BottomRight => "Внизу праворуч",
        }
    }

    pub fn top(self) -> bool {
        matches!(self, BarPlace::TopLeft | BarPlace::TopCenter | BarPlace::TopRight)
    }

    /// −1 — ліворуч, 0 — посередині, 1 — праворуч.
    pub fn column(self) -> i32 {
        match self {
            BarPlace::TopLeft | BarPlace::BottomLeft => -1,
            BarPlace::TopCenter | BarPlace::BottomCenter => 0,
            BarPlace::TopRight | BarPlace::BottomRight => 1,
        }
    }
}

/// Колір значка в повідомленні.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BarTint {
    /// бурштин, зі сяйвом
    Success,
    /// червоний, зі сяйвом і «ні-ні»
    Warning,
    /// сірий
    Neutral,
    /// світла нитка
    Accent,
}

impl BarTint {
    pub fn color(self) -> Rgb {
        match self {
            BarTint::Success => colors::AMBER,
            BarTint::Warning => colors::SIGNAL,
            BarTint::Neutral => colors::ASH,
            BarTint::Accent => colors::FILAMENT,
        }
    }
}

/// Що показує смужка.
#[derive(Clone, Debug, PartialEq)]
pub enum BarState {
    Recording,
    Transcribing,
    /// вставлено; підпис-подробиця, напр. «23 слова» (порожній — без подробиці)
    Done(String),
    /// повідомлення: значок (назва як у SF Symbols, див. [`crate::icons::NAMES`]), колір, заголовок, подробиця
    Message {
        icon: String,
        tint: BarTint,
        title: String,
        detail: Option<String>,
    },
}

impl BarState {
    /// Зручний конструктор повідомлення.
    pub fn message(icon: &str, tint: BarTint, title: &str, detail: Option<&str>) -> BarState {
        BarState::Message {
            icon: icon.into(),
            tint,
            title: title.into(),
            detail: detail.map(Into::into),
        }
    }
}

// MARK: - Гучність

/// Гучність під час запису, згладжена двічі: «швидка» (для стовпчиків і хвилі) і «повільна» (для сяйва).
#[derive(Clone, Debug, Default)]
pub struct LevelHistory {
    start: f64,
    slots: Vec<f32>,
    ts: Vec<f64>,
    fast_v: Vec<f32>,
    slow_v: Vec<f32>,
    last_t: Option<f64>,
    f: f32,
    s: f32,
}

impl LevelHistory {
    /// Ширина «слота» стрічки, с.
    pub const SLOT: f64 = 0.07;

    pub fn new() -> LevelHistory {
        LevelHistory::default()
    }

    pub fn start(&self) -> f64 {
        self.start
    }

    pub fn slots(&self) -> &[f32] {
        &self.slots
    }

    pub fn reset(&mut self, t: f64) {
        self.start = t;
        self.slots.clear();
        self.ts.clear();
        self.fast_v.clear();
        self.slow_v.clear();
        self.last_t = None;
        self.f = 0.0;
        self.s = 0.0;
    }

    /// Нова гучність `v` (0…1) у момент `t`.
    pub fn add(&mut self, v: f32, t: f64) {
        let dt = self.last_t.map_or(0.021, |l| (t - l).clamp(0.001, 0.2));
        self.last_t = Some(t);
        self.f += (v - self.f) * (1.0 - (-dt / if v > self.f { 0.07 } else { 0.26 }).exp()) as f32;
        self.s += (v - self.s) * (1.0 - (-dt / if v > self.s { 0.25 } else { 0.7 }).exp()) as f32;
        self.ts.push(t);
        self.fast_v.push(self.f);
        self.slow_v.push(self.s);
        if self.ts.len() > 400 && t - self.ts[0] > 3.0 {
            self.ts.drain(..100);
            self.fast_v.drain(..100);
            self.slow_v.drain(..100);
        }
        let k = ((t - self.start) / Self::SLOT) as i64;
        // понад добу запису — певно, забули reset; не роздуваємо пам'ять
        if (0..1_250_000).contains(&k) {
            let k = k as usize;
            if k >= self.slots.len() {
                self.slots.resize(k + 1, 0.0);
            }
            self.slots[k] = self.slots[k].max(self.f);
        }
    }

    pub fn slot_level(&self, k: i64) -> f32 {
        if k >= 0 && (k as usize) < self.slots.len() {
            self.slots[k as usize]
        } else {
            0.0
        }
    }

    /// Плавна гучність у момент t (на 30 мс позаду, щоб завжди було між якими відліками тягнути лінію).
    pub fn fast(&self, t: f64) -> f32 {
        self.value(&self.fast_v, t - 0.03)
    }

    pub fn slow(&self, t: f64) -> f32 {
        self.value(&self.slow_v, t - 0.03)
    }

    fn value(&self, arr: &[f32], t: f64) -> f32 {
        let (Some(&last_t), Some(&last_v)) = (self.ts.last(), arr.last()) else {
            return 0.0;
        };
        if t >= last_t {
            // нових відліків нема — плавно гасимо
            let gap = t - last_t;
            return if gap < 0.12 {
                last_v
            } else {
                last_v * (-(gap - 0.12) / 0.3).exp() as f32
            };
        }
        if t <= self.ts[0] {
            return arr[0];
        }
        let (mut lo, mut hi) = (0, self.ts.len() - 1);
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if self.ts[mid] <= t {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let k = ((t - self.ts[lo]) / (self.ts[hi] - self.ts[lo]).max(1e-6)) as f32;
        arr[lo] + (arr[hi] - arr[lo]) * k
    }

    /// Початки гучних складів: не частіше ніж раз на `gap` с, ще «живі» (молодші за `life`).
    pub fn onsets(&self, t: f64, threshold: f32, gap: f64, life: f64) -> Vec<f64> {
        let mut out = Vec::new();
        let mut last = f64::NEG_INFINITY;
        let mut prev = 0.0;
        for (&ti, &v) in self.ts.iter().zip(&self.fast_v) {
            if ti > t {
                break;
            }
            if v >= threshold && prev < threshold && ti - last >= gap {
                if t - ti <= life {
                    out.push(ti);
                }
                last = ti;
            }
            prev = v;
        }
        out
    }
}

// MARK: - Стрічка спектра

/// Стрічка спектра: картинка 120 стовпчиків × 28 рядків (RGBA, premultiplied); новий стовпчик дописується
/// праворуч, решта зсувається. Угорі — високі частоти.
#[derive(Clone, Debug)]
pub struct SpectrumTape {
    px: Vec<u8>,
    prev: [f32; BANDS],
    last_t: f64,
    period: f64,
    has_image: bool,
}

impl Default for SpectrumTape {
    fn default() -> Self {
        SpectrumTape::new()
    }
}

impl SpectrumTape {
    pub const COLUMNS: usize = 120;
    pub const ROWS: usize = BANDS;

    pub fn new() -> SpectrumTape {
        SpectrumTape {
            px: vec![0; Self::COLUMNS * Self::ROWS * 4],
            prev: [0.0; BANDS],
            last_t: 0.0,
            period: 0.0213,
            has_image: false,
        }
    }

    pub fn reset(&mut self) {
        self.px.fill(0);
        self.prev = [0.0; BANDS];
        self.last_t = 0.0;
        self.has_image = false;
    }

    /// Час останнього стовпчика (0 — ще не було).
    pub fn last_t(&self) -> f64 {
        self.last_t
    }

    /// Середній проміжок між стовпчиками, с.
    pub fn period(&self) -> f64 {
        self.period
    }

    /// Картинка є, щойно додано хоч один стовпчик.
    pub fn has_image(&self) -> bool {
        self.has_image
    }

    /// Пікселі 120×28, RGBA premultiplied, рядок за рядком.
    pub fn pixels(&self) -> &[u8] {
        &self.px
    }

    /// Новий стовпчик: рівні смуг 0…1 (від низьких частот до високих), момент `t`.
    /// Яких смуг бракує — вважаються тишею.
    pub fn add(&mut self, levels: &[f32], t: f64) {
        if self.last_t > 0.0 {
            self.period += ((t - self.last_t).clamp(0.005, 0.05) - self.period) * 0.1;
        }
        self.last_t = t;
        let w = Self::COLUMNS;
        let stride = w * 4;
        for r in 0..Self::ROWS {
            let row = r * stride;
            self.px.copy_within(row + 4..row + stride, row);
        }
        for r in 0..Self::ROWS {
            let band = Self::ROWS - 1 - r;
            let level = levels.get(band).copied().unwrap_or(0.0);
            let v = 0.65 * level + 0.35 * self.prev[band]; // легке згладження в часі
            self.prev[band] = level;
            let (cr, cg, cb, ca) = Self::heat(v as f64);
            let i = r * stride + (w - 1) * 4;
            self.px[i] = (cr * ca * 255.0) as u8;
            self.px[i + 1] = (cg * ca * 255.0) as u8;
            self.px[i + 2] = (cb * ca * 255.0) as u8;
            self.px[i + 3] = (ca * 255.0) as u8;
        }
        self.has_image = true;
    }

    /// Тиша — прозоро; далі жар → бурштин → нитка → майже біле. (r, g, b, a), не premultiplied.
    pub fn heat(v: f64) -> (f64, f64, f64, f64) {
        let a = smooth(0.1, 0.45, v);
        let (e, am, fi) = (
            rgb64(colors::EMBER),
            rgb64(colors::AMBER),
            rgb64(colors::FILAMENT),
        );
        let c = if v < 0.5 {
            e
        } else if v < 0.78 {
            mix64(e, am, (v - 0.5) / 0.28)
        } else if v < 0.93 {
            mix64(am, fi, (v - 0.78) / 0.15)
        } else {
            mix64(fi, (1.0, 0.97, 0.92), (v - 0.93) / 0.07)
        };
        (c.0, c.1, c.2, a)
    }
}

fn rgb64(c: Rgb) -> (f64, f64, f64) {
    // ті самі десяткові константи, що в Swift (f32 → f64 дає хвости, тож округлюємо до тисячних)
    let r = |v: f32| (v as f64 * 1000.0).round() / 1000.0;
    (r(c.r), r(c.g), r(c.b))
}

fn mix64(a: (f64, f64, f64), b: (f64, f64, f64), t: f64) -> (f64, f64, f64) {
    (
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

fn smooth(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// MARK: - Модель

/// Як виглядає вся смужка в момент t: масштаб (від центру капсули), прозорість, зсув у pt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub scale: f32,
    pub alpha: f32,
    pub dx: f32,
    pub dy: f32,
}

/// Стан смужки. Усі методи беруть час `t` у секундах (монотонний годинник програми).
///
/// Типовий цикл (як `BarController` на Mac):
/// - запис почався: [`BarModel::begin_recording`] і [`BarModel::show`] з [`BarState::Recording`];
/// - кожні ~20 мс: [`BarModel::level`] (гучність 0…1 і, для «Спектра», 28 смуг 0…1);
/// - далі `show(Transcribing)`, `show(Done("23 слова"))` або `show(Message{…})`;
/// - [`BarModel::hide`]; вікно можна ховати, коли [`BarModel::hide_finished`].
#[derive(Clone)]
pub struct BarModel {
    pub style: BarStyle,
    /// де смужка на екрані: до цього краю тулиться капсула, звідти вона з'являється
    pub place: BarPlace,
    /// початок запису (для часу «0:03» і стрічки)
    pub rec_start: f64,
    pub levels: LevelHistory,
    pub spectrum: SpectrumTape,
    state: BarState,
    state_at: f64,
    shown_at: f64,
    hide_at: Option<f64>,
    w_from: f32,
    w_to: f32,
    w_at: f64,
    fonts: Arc<Fonts>,
    /// підпис стану «вставлено» мовою інтерфейсу (типово [`DONE_TITLE`])
    pub done_title: String,
    /// підпис стану «розпізнаю» мовою інтерфейсу, без крапок (типово [`TRANSCRIBING_TITLE`])
    pub transcribing_title: String,
}

impl Default for BarModel {
    fn default() -> Self {
        BarModel::new()
    }
}

impl std::fmt::Debug for BarModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BarModel")
            .field("style", &self.style)
            .field("state", &self.state)
            .field("state_at", &self.state_at)
            .field("shown_at", &self.shown_at)
            .field("hide_at", &self.hide_at)
            .finish_non_exhaustive()
    }
}

impl BarModel {
    /// Модель із системними шрифтами ([`Fonts::shared`]).
    pub fn new() -> BarModel {
        BarModel::with_fonts(Fonts::shared())
    }

    /// Модель зі своїми шрифтами: ними міряється ширина капсули й пише рендер.
    pub fn with_fonts(fonts: Arc<Fonts>) -> BarModel {
        BarModel {
            style: BarStyle::default(),
            place: BarPlace::default(),
            rec_start: 0.0,
            levels: LevelHistory::new(),
            spectrum: SpectrumTape::new(),
            state: BarState::Recording,
            state_at: 0.0,
            shown_at: -10.0,
            hide_at: None,
            w_from: 200.0,
            w_to: 200.0,
            w_at: 0.0,
            fonts,
            done_title: DONE_TITLE.into(),
            transcribing_title: TRANSCRIBING_TITLE.into(),
        }
    }

    pub fn fonts(&self) -> &Arc<Fonts> {
        &self.fonts
    }

    pub fn set_fonts(&mut self, fonts: Arc<Fonts>) {
        self.fonts = fonts;
    }

    pub fn state(&self) -> &BarState {
        &self.state
    }

    /// Коли настав поточний стан.
    pub fn state_at(&self) -> f64 {
        self.state_at
    }

    /// Коли смужка почала з'являтися.
    pub fn shown_at(&self) -> f64 {
        self.shown_at
    }

    pub fn hide_at(&self) -> Option<f64> {
        self.hide_at
    }

    /// Новий стан. `appearing` — смужка щойно з'являється (пружина знизу, ширина від половини).
    pub fn set(&mut self, s: BarState, t: f64, appearing: bool) {
        let target = self.width_for(&s, self.style);
        if appearing {
            self.shown_at = t;
            self.hide_at = None;
            self.w_from = target * 0.5;
        } else {
            self.w_from = self.width(t);
        }
        self.w_to = target;
        self.w_at = t;
        self.state = s;
        self.state_at = t;
    }

    /// Як `BarController.show`: `visible` — чи вікно смужки зараз на екрані.
    /// Якщо його не видно (або воно саме ховається), смужка з'являється наново.
    pub fn show(&mut self, s: BarState, t: f64, visible: bool) {
        let appearing = !visible || self.hiding();
        self.set(s, t, appearing);
    }

    /// Почати зникнення (капсула стискається вниз за 0,22 с).
    pub fn start_hide(&mut self, t: f64) {
        if self.hide_at.is_none() {
            self.hide_at = Some(t);
        }
    }

    /// Те саме, що [`BarModel::start_hide`].
    pub fn hide(&mut self, t: f64) {
        self.start_hide(t);
    }

    pub fn hiding(&self) -> bool {
        self.hide_at.is_some()
    }

    /// Зникнення скінчилось — вікно можна сховати (на Mac — через 0,26 с після hide).
    pub fn hide_finished(&self, t: f64) -> bool {
        self.hide_at.is_some_and(|h| t - h >= 0.26)
    }

    /// Як `BarController.beginRecording`: час запису з нуля, порожні гучність і спектр.
    pub fn begin_recording(&mut self, t: f64) {
        self.rec_start = t;
        self.levels.reset(t);
        self.spectrum.reset();
    }

    /// Як `BarController.level`: гучність 0…1 у момент `t`; `bands` — 28 смуг 0…1 для «Спектра».
    pub fn level(&mut self, v: f32, t: f64, bands: Option<&[f32]>) {
        self.levels.add(v, t);
        if let Some(b) = bands {
            self.spectrum.add(b, t);
        }
    }

    /// Ширина капсули в момент t, pt (пружина між станами).
    pub fn width(&self, t: f64) -> f32 {
        self.w_from + (self.w_to - self.w_from) * spring_ease((t - self.w_at) / 0.5) as f32
    }

    /// Ширина капсули для стану (без анімації), pt.
    pub fn width_for(&self, s: &BarState, style: BarStyle) -> f32 {
        let tw = |s: &str, w: Weight| self.fonts.text_width(s, w, TEXT_SIZE).ceil();
        match s {
            BarState::Recording => style.recording_width(),
            // довший підпис іншою мовою — капсула ширша (з місцем для трьох крапок)
            BarState::Transcribing => {
                let title = format!("{}...", self.transcribing_title);
                (52.0 + tw(&title, Weight::Semibold) + 20.0).clamp(168.0, 420.0)
            }
            BarState::Done(d) => {
                let detail = if d.is_empty() {
                    0.0
                } else {
                    5.0 + tw(&format!("· {d}"), Weight::Regular)
                };
                (44.0 + tw(&self.done_title, Weight::Semibold) + detail + 18.0).clamp(150.0, 420.0)
            }
            BarState::Message { title, detail, .. } => {
                let detail = detail
                    .as_ref()
                    .map_or(0.0, |d| 5.0 + tw(&format!("· {d}"), Weight::Regular));
                (42.0 + tw(title, Weight::Semibold) + detail + 18.0).clamp(130.0, 420.0)
            }
        }
    }

    /// Поява (пружина від краю екрана), зникнення (стискання до краю), «ні-ні» для помилки.
    pub fn look(&self, t: f64) -> Look {
        let a = t - self.shown_at;
        let mut scale = 0.62 + 0.38 * spring_ease(a / 0.5);
        let mut alpha = clamp01(a / 0.14);
        let mut dy = 12.0 * (1.0 - ease_out(a / 0.4));
        if let Some(h) = self.hide_at {
            let q = clamp01((t - h) / 0.22);
            scale *= 1.0 - 0.14 * q;
            alpha *= 1.0 - q;
            dy += 10.0 * q;
        }
        let mut dx = 0.0;
        if let BarState::Message {
            tint: BarTint::Warning,
            ..
        } = self.state
        {
            let s = t - self.state_at;
            dx = (s * 46.0).sin() * 6.5 * (1.0 - s / 0.5).max(0.0);
        }
        if self.place.top() {
            dy = -dy; // вгорі виїжджає згори і ховається вгору
        }
        Look {
            scale: scale as f32,
            alpha: alpha as f32,
            dx: dx as f32,
            dy: dy as f32,
        }
    }

    /// Чи треба ще перемальовувати (щось рухається). Запис і «розпізнаю» рухаються завжди;
    /// решта — поки йдуть пружини, галочка, сяйво й «ні-ні» (~1,5 с) або зникнення.
    pub fn animating(&self, t: f64) -> bool {
        match self.state {
            BarState::Recording | BarState::Transcribing => true,
            _ => {
                self.hide_at.is_some_and(|h| t - h < 0.3)
                    || t - self.state_at < 3.0
                    || t - self.shown_at < 1.0
            }
        }
    }
}
