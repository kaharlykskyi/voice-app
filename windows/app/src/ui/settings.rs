//! Вікно «Налаштування» (як вікно налаштувань на Mac): графітове тло, як у «Історії»; ліворуч — смуга з логотипом,
//! великою назвою і п'ятьма розділами (обраний — бурштинова капсула), праворуч — назва розділу і його блоки
//! (заголовок, перемикач чи кнопка, сіра примітка).
//! Розділи: Диктовка (ключ AssemblyAI, мова, клавіша, словник), Вигляд (мова інтерфейсу, смужка),
//! Звуки (набори, пади, гучність), Записи (скільки зберігати, видалити), Система (запуск, видалити Voice).
//! Клавіші (`settings_keys`): у «Звуках» ↑↓ — інший набір, пробіл — послухати ще раз. Esc обробляє власник вікна.
use super::history::{font_title, install_title_font, lh, studio_backdrop};
use super::sounds::{self, SoundsAction, SoundsState};
use super::widgets::*;
use crate::i18n::{self, plural, t, tf, Lang};
use crate::model::{BarStyle, TriggerKey};
use crate::theme::{op, Palette};
use egui::{pos2, vec2, Align, Align2, CornerRadius, Id, Layout, Rect, Sense, Ui, UiBuilder, Vec2};
use egui_phosphor::{fill as phf, regular as ph};

/// Розмір вікна за замовчуванням і найменший (як на Mac).
pub const WINDOW_SIZE: Vec2 = Vec2::new(780.0, 560.0);
pub const MIN_SIZE: Vec2 = Vec2::new(720.0, 520.0);
/// Ширина лівої смуги з розділами.
pub const SIDEBAR_WIDTH: f32 = 210.0;
/// Кроки «Скільки зберігати»: 100…1000 МБ і «Без обмежень» (0).
pub const LIMIT_STEPS: [u32; 11] = [100, 200, 300, 400, 500, 600, 700, 800, 900, 1000, 0];
/// Найширший перемикач чи поле в розділі.
const CONTROL_W: f32 = 440.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum Section {
    #[default]
    Dictation,
    Look,
    Sounds,
    Recordings,
    System,
}

impl Section {
    pub const ALL: [Section; 5] = [Section::Dictation, Section::Look, Section::Sounds, Section::Recordings, Section::System];

    /// Назва українською (перекладається, коли малюється).
    pub fn title(self) -> &'static str {
        match self {
            Section::Dictation => "Диктовка",
            Section::Look => "Вигляд",
            Section::Sounds => "Звуки",
            Section::Recordings => "Записи",
            Section::System => "Система",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Section::Dictation => phf::MICROPHONE,
            Section::Look => phf::PAINT_BRUSH,
            Section::Sounds => phf::SPEAKER_HIGH,
            Section::Recordings => phf::WAVEFORM,
            Section::System => phf::GEAR_SIX,
        }
    }

    /// Для імен файлів перевірки вигляду.
    pub fn id(self) -> &'static str {
        match self {
            Section::Dictation => "dictation",
            Section::Look => "look",
            Section::Sounds => "sounds",
            Section::Recordings => "recordings",
            Section::System => "system",
        }
    }
}

/// Що написано під полем ключа.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyNote {
    Checking,
    Works,
    Rejected,
    Offline,
}

impl KeyNote {
    /// (текст українською, це помилка?)
    fn text(self) -> (&'static str, bool) {
        match self {
            KeyNote::Checking => ("Перевіряю…", false),
            KeyNote::Works => ("Ключ працює.", false),
            KeyNote::Rejected => ("Ключ не підходить. Перевір і встав ще раз.", true),
            KeyNote::Offline => ("Немає зв'язку. Ключ перевіримо пізніше.", false),
        }
    }
}

/// Незворотні дії, які спершу треба підтвердити.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirm {
    DeleteAudio,
    Uninstall,
}

/// Що показує вікно (стан програми + те, що вводять).
#[derive(Clone, Debug)]
pub struct SettingsModel {
    pub section: Section,
    /// останні 6 символів ключа; None — ключа немає
    pub key_tail: Option<String>,
    pub key_input: String,
    pub key_note: Option<KeyNote>,
    /// поставити курсор у поле ключа на наступному кадрі
    pub focus_key: bool,
    /// мова диктовки: "uk" | "en" | "ru"
    pub language: String,
    /// мова інтерфейсу: "uk" | "en" | "ru"
    pub ui_language: String,
    pub trigger: TriggerKey,
    pub style: BarStyle,
    pub vocabulary_size: usize,
    /// скільки займає звук диктовок: байтів, файлів
    pub audio_bytes: u64,
    pub audio_files: usize,
    /// ліміт звуку, МБ; 0 — без обмежень
    pub audio_limit_mb: u32,
    /// крок повзунка ліміту, поки його тягнуть (застосовується, коли відпустили)
    limit_drag: Option<usize>,
    pub login: bool,
    pub confirm: Option<Confirm>,
    pub sounds: SoundsState,
    /// для перевірки вигляду: без анімацій і прокрутки
    pub snapshot: bool,
}

impl Default for SettingsModel {
    fn default() -> Self {
        SettingsModel {
            section: Section::Dictation,
            key_tail: None,
            key_input: String::new(),
            key_note: None,
            focus_key: false,
            language: "uk".into(),
            ui_language: "uk".into(),
            trigger: TriggerKey::RIGHT_ALT,
            style: BarStyle::Wave,
            vocabulary_size: 0,
            audio_bytes: 0,
            audio_files: 0,
            audio_limit_mb: voice_core::settings::DEFAULT_AUDIO_LIMIT_MB,
            limit_drag: None,
            login: false,
            confirm: None,
            sounds: SoundsState::new("ticks", 0.15),
            snapshot: false,
        }
    }
}

impl SettingsModel {
    /// Вікно відкривають (знову): без підтверджень і недотягнутого повзунка.
    pub fn reset_transient(&mut self) {
        self.confirm = None;
        self.limit_drag = None;
    }
}

/// Що натиснули у вікні — виконує програма після кадру.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingsAction {
    /// новий ключ: першим у keys.txt, потім перевірити
    SaveKey(String),
    /// відкрити сторінку ключів AssemblyAI
    GetKey,
    SetLanguage(&'static str),
    SetTrigger(&'static str),
    OpenVocabulary,
    SetUiLanguage(&'static str),
    /// обрано вигляд смужки (або ще раз той самий — показати смужку)
    SetStyle(BarStyle),
    Sound(SoundsAction),
    /// новий ліміт звуку, МБ (0 — без обмежень)
    SetAudioLimit(u32),
    DeleteAudio,
    SetLaunchAtLogin(bool),
    Uninstall,
}

/// Клавіші вікна; викликати щокадру перед `settings_ui`. Esc (закрити) обробляє власник вікна.
pub fn settings_keys(ctx: &egui::Context, m: &mut SettingsModel, out: &mut Vec<SettingsAction>) {
    if m.section == Section::Sounds {
        let mut so = Vec::new();
        sounds::sounds_keys(ctx, &mut m.sounds, &mut so);
        out.extend(so.into_iter().map(SettingsAction::Sound));
    }
}

/// Звідки починається вміст (на Mac — місце під кнопки вікна, на Windows є звичайний заголовок).
fn top_inset() -> f32 {
    if cfg!(windows) { 22.0 } else { 46.0 }
}

pub fn settings_ui(ui: &mut Ui, m: &mut SettingsModel, out: &mut Vec<SettingsAction>) {
    install_title_font(ui.ctx());
    let full = ui.max_rect();
    studio_backdrop(ui, full);
    let side = Rect::from_min_size(full.min, vec2(SIDEBAR_WIDTH, full.height()));
    sidebar(ui, side, m);
    let pane = Rect::from_min_max(pos2(side.right(), full.top()), full.max);
    content(ui, pane, m, out);
}

// MARK: - Ліва смуга

/// Найбільший кегль (до `max`), з яким текст влазить у ширину.
fn fit_size(ui: &Ui, text: &str, max: f32, width: f32) -> f32 {
    let w = text_width(ui, text, &font_title(ui, max));
    if w <= width { max } else { (max * width / w).floor().max(14.0) }
}

fn sidebar(ui: &mut Ui, rect: Rect, m: &mut SettingsModel) {
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::ZERO, Palette::SMOKE2);
    p.rect_filled(Rect::from_min_max(pos2(rect.right() - 1.0, rect.top()), rect.max), CornerRadius::ZERO, op(Palette::PAPER, 0.06));
    let x0 = rect.left() + 22.0;
    let mut y = rect.top() + top_inset();
    logo_mark(ui, Rect::from_min_size(pos2(x0, y), vec2(18.0, 18.0)));
    p.text(pos2(x0 + 26.0, y + 9.0), Align2::LEFT_CENTER, "Voice", font_semi(12.5), op(Palette::PAPER, 0.75));
    y += 18.0 + 16.0;
    let title = t("Налаштування");
    let size = fit_size(ui, title, 26.0, rect.width() - 44.0);
    p.text(pos2(x0, y + lh(26.0) / 2.0), Align2::LEFT_CENTER, title, font_title(ui, size), Palette::PAPER);
    y += lh(26.0) + 18.0;
    for s in Section::ALL {
        let r = Rect::from_min_size(pos2(rect.left() + 12.0, y), vec2(rect.width() - 24.0, 34.0));
        let resp = ui.interact(r, Id::unique(("voice-settings-section", s)), Sense::click());
        let h = hover_t(ui, &resp);
        let on = m.section == s;
        if on {
            p.rect_filled(r, CornerRadius::same(17), Palette::AMBER);
        } else if h > 0.0 {
            p.rect_filled(r, CornerRadius::same(17), op(Palette::PAPER, 0.05 * h));
        }
        let c = if on { Palette::SMOKE } else { op(Palette::PAPER, 0.78 + 0.2 * h) };
        let ic = if on { Palette::SMOKE } else { op(Palette::AMBER, 0.9) };
        p.text(pos2(r.left() + 14.0, r.center().y), Align2::LEFT_CENTER, s.icon(), font_icon_fill(14.0), ic);
        let g = one_line(ui, t(s.title()), font_semi(13.0), c, r.width() - 50.0);
        p.galley(pos2(r.left() + 38.0, r.center().y - g.size().y / 2.0), g, c);
        if resp.clicked() && !on {
            m.section = s;
            m.reset_transient();
        }
        y += 34.0 + 4.0;
    }
}

// MARK: - Правий бік

fn content(ui: &mut Ui, pane: Rect, m: &mut SettingsModel, out: &mut Vec<SettingsAction>) {
    let x0 = pane.left() + 34.0;
    let x1 = pane.right() - 34.0;
    // назва розділу — врівень із «Налаштування» ліворуч
    let ty = pane.top() + top_inset() + 18.0 + 16.0;
    ui.painter().text(pos2(x0, ty + lh(26.0) / 2.0), Align2::LEFT_CENTER, t(m.section.title()), font_title(ui, 24.0), Palette::PAPER);
    let mut top = ty + lh(26.0) + 16.0;
    let mut bottom = pane.bottom() - 12.0;
    if m.section == Section::Sounds {
        bottom = pane.bottom() - sounds::KEYS_H;
        sounds::sounds_keys_hint(ui, Rect::from_min_max(pos2(pane.left(), bottom), pane.max));
        // пояснення й гучність — над списком, не прокручуються
        let head = Rect::from_min_max(pos2(x0, top), pos2(x1, bottom));
        let mut hu = ui.new_child(UiBuilder::new().max_rect(head).layout(Layout::top_down(Align::Min)));
        let mut so = Vec::new();
        sounds::sounds_header(&mut hu, &mut m.sounds, &mut so);
        out.extend(so.into_iter().map(SettingsAction::Sound));
        top = hu.min_rect().bottom() + 16.0;
    }
    if m.section == Section::System {
        let v = tf("Voice {0}", &[&env!("CARGO_PKG_VERSION")]);
        ui.painter().text(pos2(x0, pane.bottom() - 22.0), Align2::LEFT_CENTER, v, font(11.5), Palette::DIM);
        bottom = pane.bottom() - 40.0;
    }
    // вміст прокручується (смуга прокрутки — біля правого краю вікна)
    let area = Rect::from_min_max(pos2(x0 - 8.0, top), pos2(pane.right() - 10.0, bottom));
    let mut child = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min)));
    child.set_clip_rect(area.intersect(ui.clip_rect()));
    let width = x1 - x0;
    let (snapshot, section) = (m.snapshot, m.section);
    let mut body = |ui: &mut Ui| {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(width);
                match m.section {
                    Section::Dictation => dictation(ui, m, out),
                    Section::Look => look(ui, m, out),
                    Section::Sounds => {
                        let mut so = Vec::new();
                        let snapshot = m.snapshot;
                        sounds::sound_list(ui, &mut m.sounds, snapshot, &mut so);
                        out.extend(so.into_iter().map(SettingsAction::Sound));
                    }
                    Section::Recordings => recordings(ui, m, out),
                    Section::System => system(ui, m, out),
                }
                ui.add_space(12.0);
            });
        });
    };
    if snapshot {
        body(&mut child);
    } else {
        egui::ScrollArea::vertical()
            .id_salt(("voice-settings", section))
            .auto_shrink([false, false])
            .show(&mut child, |ui| body(ui));
    }
}

/// Блок налаштування: заголовок, вміст, сіра примітка.
fn block(ui: &mut Ui, title: &str, note: Option<&str>, add: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 17.0), Sense::hover());
    ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, title, font_semi(13.0), op(Palette::PAPER, 0.92));
    ui.add_space(8.0);
    add(ui);
    if let Some(n) = note {
        ui.add_space(8.0);
        let g = wrapped(ui, n, font(12.0), Palette::ASH, w.min(CONTROL_W + 40.0), 4, 0.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y), Sense::hover());
        ui.painter().galley(r.min, g, Palette::ASH);
    }
    ui.add_space(22.0);
}

/// Вміст завширшки не більше `CONTROL_W` (перемикачі, поле).
fn narrow<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let w = ui.available_width().min(CONTROL_W);
    ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(w);
        add(ui)
    })
    .inner
}

fn languages() -> Vec<(&'static str, &'static str)> {
    Lang::ALL.iter().map(|l| (l.id(), l.native_name())).collect()
}

fn lang_id(id: &str) -> &'static str {
    Lang::from_id(id).id()
}

// MARK: - Диктовка

fn dictation(ui: &mut Ui, m: &mut SettingsModel, out: &mut Vec<SettingsAction>) {
    let key_note = m.key_tail.is_none().then(|| t("Потрібен для розпізнавання. Безкоштовний."));
    block(ui, t("Ключ AssemblyAI"), key_note, |ui| {
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
        match &m.key_tail {
            Some(tail) => {
                let s = tf("Налаштовано · …{0}", &[tail]);
                ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, s, font(12.5), op(Palette::PAPER, 0.8));
            }
            None => {
                ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, t("Не налаштовано"), font_semi(12.5), Palette::SIGNAL);
            }
        }
        ui.add_space(9.0);
        let fw = w.min(CONTROL_W);
        let (fr, _) = ui.allocate_exact_size(vec2(fw, 34.0), Sense::hover());
        let focus = std::mem::take(&mut m.focus_key) && !m.snapshot;
        let resp = secure_field(ui, fr, &mut m.key_input, t("Встав ключ (Ctrl+V)"), Id::unique("voice-settings-key"), focus);
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if let Some(note) = m.key_note {
            let (text, err) = note.text();
            ui.add_space(8.0);
            let c = if err { Palette::SIGNAL } else { Palette::ASH };
            let g = wrapped(ui, t(text), font(12.0), c, fw, 3, 0.0);
            let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y), Sense::hover());
            ui.painter().galley(r.min, g, c);
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let key: String = m.key_input.split_whitespace().collect();
            if (primary_button(ui, t("Зберегти"), None, ph::CHECK, 30.0).clicked() || enter) && !key.is_empty() {
                m.key_input.clear();
                out.push(SettingsAction::SaveKey(key));
            }
            ui.add_space(8.0);
            if ghost_button(ui, t("Отримати ключ"), ph::ARROW_UP_RIGHT, None, 30.0).clicked() {
                out.push(SettingsAction::GetKey);
            }
        });
    });
    let lang = lang_id(&m.language);
    let note = if lang == "uk" {
        t("Розпізнається після запису, за 2-4 с.")
    } else {
        t("Текст з'являється одразу.")
    };
    block(ui, t("Мова диктовки"), Some(note), |ui| {
        if let Some(id) = narrow(ui, |ui| segmented(ui, "language", &languages(), lang)) {
            out.push(SettingsAction::SetLanguage(lang_id(&id)));
        }
    });
    block(ui, t("Клавіша для диктовки"), Some(t("Двічі, щоб почати. Ще раз, щоб закінчити.")), |ui| {
        let opts: Vec<(&str, &str)> = TriggerKey::ALL.iter().map(|k| (k.id, t(k.short_title))).collect();
        if let Some(id) = narrow(ui, |ui| segmented(ui, "trigger", &opts, m.trigger.id)) {
            out.push(SettingsAction::SetTrigger(TriggerKey::by_id(&id).id));
        }
    });
    let note = t("Слова, які треба писати саме так: API, Laravel.");
    block(ui, t("Словник"), Some(note), |ui| {
        let n = m.vocabulary_size as i64;
        let d = if n == 0 { t("порожній").to_string() } else { format!("{} {}", i18n::group(n), plural(n, "термін", "терміни", "термінів")) };
        if narrow(ui, |ui| field_button(ui, phf::BOOK_OPEN_TEXT, t("Відкрити словник"), &d, false)).clicked() {
            out.push(SettingsAction::OpenVocabulary);
        }
    });
}

// MARK: - Вигляд

fn look(ui: &mut Ui, m: &mut SettingsModel, out: &mut Vec<SettingsAction>) {
    block(ui, t("Мова інтерфейсу"), None, |ui| {
        let cur = lang_id(&m.ui_language);
        if let Some(id) = narrow(ui, |ui| segmented(ui, "ui-language", &languages(), cur)) {
            out.push(SettingsAction::SetUiLanguage(lang_id(&id)));
        }
    });
    block(ui, t("Вигляд смужки"), Some(t("Натисни, щоб побачити.")), |ui| {
        let opts: Vec<(&str, &str)> = BarStyle::ALL.iter().map(|s| (s.id(), t(s.title()))).collect();
        // і повторний клік по обраному — теж показати смужку
        if let Some(id) = narrow(ui, |ui| segmented_click(ui, "style", &opts, m.style.id())) {
            out.push(SettingsAction::SetStyle(BarStyle::by_id(&id)));
        }
    });
}

// MARK: - Записи

/// «300 МБ», «1 ГБ», «Без обмежень».
pub fn limit_title(mb: u32) -> String {
    match mb {
        0 => t("Без обмежень").to_string(),
        1000 => i18n::unit("{0} ГБ", "1"),
        v => i18n::unit("{0} МБ", &v.to_string()),
    }
}

/// Крок повзунка для ліміту (найближчий; невідоме — 300 МБ).
fn limit_step(mb: u32) -> usize {
    if mb == 0 {
        return LIMIT_STEPS.len() - 1;
    }
    (0..LIMIT_STEPS.len() - 1).min_by_key(|&i| LIMIT_STEPS[i].abs_diff(mb)).unwrap_or(2)
}

fn recordings(ui: &mut Ui, m: &mut SettingsModel, out: &mut Vec<SettingsAction>) {
    let w = ui.available_width();
    let n = m.audio_files as i64;
    let files = format!("{} {}", i18n::group(n), plural(n, "запис", "записи", "записів"));
    let usage = tf("Зараз: {0}, {1}.", &[&i18n::size(m.audio_bytes), &files]);
    let g = wrapped(ui, &usage, font(13.5), op(Palette::PAPER, 0.88), w, 2, 0.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, Palette::PAPER);
    ui.add_space(20.0);
    let note = t("Старі записи видаляються самі. Текст лишається.");
    block(ui, t("Зберігати не більше"), Some(note), |ui| {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width().min(CONTROL_W), 26.0), Sense::hover());
        let steps = LIMIT_STEPS.len();
        let cur = m.limit_drag.unwrap_or_else(|| limit_step(m.audio_limit_mb));
        let label_w = 130.0;
        let track = Rect::from_min_max(pos2(row.left() + 8.0, row.top()), pos2(row.right() - label_w, row.bottom() - 6.0));
        let (resp, v) = warm_track(ui, track, Id::unique("voice-audio-limit"), cur as f32 / (steps - 1) as f32, steps);
        if let Some(v) = v {
            m.limit_drag = Some(((v * (steps - 1) as f32).round() as usize).min(steps - 1));
        }
        if resp.drag_stopped() || resp.clicked() {
            if let Some(i) = m.limit_drag.take() {
                if LIMIT_STEPS[i] != m.audio_limit_mb {
                    m.audio_limit_mb = LIMIT_STEPS[i];
                    out.push(SettingsAction::SetAudioLimit(LIMIT_STEPS[i]));
                }
            }
        }
        let shown = LIMIT_STEPS[m.limit_drag.unwrap_or(cur)];
        ui.painter().text(
            pos2(track.right() + 20.0, track.center().y),
            Align2::LEFT_CENTER,
            limit_title(shown),
            font_semi(13.0),
            op(Palette::PAPER, 0.92),
        );
    });
    if m.confirm == Some(Confirm::DeleteAudio) {
        match narrow(ui, |ui| confirm_row(ui, t("Видалити всі записи? Текст лишиться в історії."), t("Видалити"))) {
            Some(true) => {
                m.confirm = None;
                out.push(SettingsAction::DeleteAudio);
            }
            Some(false) => m.confirm = None,
            None => {}
        }
    } else {
        let clicked = ui.add_enabled_ui(n > 0, |ui| danger_button(ui, t("Видалити всі записи"), ph::TRASH, 30.0).clicked()).inner;
        if clicked && n > 0 {
            m.confirm = Some(Confirm::DeleteAudio);
        }
    }
}

// MARK: - Система

fn system(ui: &mut Ui, m: &mut SettingsModel, out: &mut Vec<SettingsAction>) {
    block(ui, t("Запуск"), None, |ui| {
        let sel = if m.login { "on" } else { "off" };
        let opts = [("on", t("Разом із Windows")), ("off", t("Вручну"))];
        if let Some(id) = narrow(ui, |ui| segmented(ui, "login", &opts, sel)) {
            out.push(SettingsAction::SetLaunchAtLogin(id == "on"));
        }
    });
    block(ui, t("Видалити Voice"), None, |ui| {
        if m.confirm == Some(Confirm::Uninstall) {
            let text = t("Видалити Voice і всі дані? Це не скасувати.");
            match narrow(ui, |ui| confirm_row(ui, text, t("Видалити"))) {
                Some(true) => {
                    m.confirm = None;
                    out.push(SettingsAction::Uninstall);
                }
                Some(false) => m.confirm = None,
                None => {}
            }
        } else if narrow(ui, |ui| field_button(ui, phf::TRASH, t("Видалити Voice з цього комп'ютера"), "", true)).clicked() {
            m.confirm = Some(Confirm::Uninstall);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limit_steps() {
        assert_eq!(limit_step(300), 2);
        assert_eq!(limit_step(0), 10);
        assert_eq!(limit_step(1000), 9);
        assert_eq!(limit_step(250), 1);
        assert_eq!(limit_title(300), "300\u{a0}МБ");
        assert_eq!(limit_title(1000), "1\u{a0}ГБ");
    }
}
