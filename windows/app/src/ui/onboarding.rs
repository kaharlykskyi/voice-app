//! Перший запуск без ключа AssemblyAI: вікно «Налаштуймо Voice» (те саме, що на Mac). Пояснення, три кроки —
//! зареєструватися, скопіювати ключ, вставити його — і «Перевірити й почати». Поки ключ не перевірено, Voice
//! не диктує; закрити вікно — вийти з Voice.
use super::history::{font_title, install_title_font, lh, studio_backdrop};
use super::widgets::*;
use crate::i18n::t;
use crate::theme::{op, Palette};
use egui::{pos2, vec2, Align2, Id, Rect, Stroke, Ui, UiBuilder, Vec2};
use egui_phosphor::regular as ph;

/// Розмір вікна (по центру екрана, як на Mac).
pub const WINDOW_SIZE: Vec2 = Vec2::new(560.0, 520.0);

pub const SIGNUP_URL: &str = "https://www.assemblyai.com/dashboard/signup";
pub const API_KEYS_URL: &str = "https://www.assemblyai.com/dashboard/api-keys";

/// Чому ключ не підійшов.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnboardingError {
    Rejected,
    Offline,
}

impl OnboardingError {
    fn text(self) -> &'static str {
        match self {
            OnboardingError::Rejected => "Ключ не підходить. Перевір, чи скопійовано повністю.",
            OnboardingError::Offline => "Немає зв'язку. Перевір інтернет.",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct OnboardingModel {
    pub key_input: String,
    /// іде перевірка ключа
    pub checking: bool,
    pub error: Option<OnboardingError>,
    /// поставити курсор у поле на наступному кадрі
    pub focus: bool,
    /// для перевірки вигляду: без анімацій
    pub snapshot: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum OnboardingAction {
    OpenSignup,
    OpenApiKeys,
    /// перевірити ключ (і, якщо працює, — зберегти й почати)
    Check(String),
    Quit,
}

pub fn onboarding_ui(ui: &mut Ui, m: &mut OnboardingModel, out: &mut Vec<OnboardingAction>) {
    install_title_font(ui.ctx());
    let full = ui.max_rect();
    studio_backdrop(ui, full);
    let x0 = full.left() + 40.0;
    let x1 = full.right() - 40.0;
    let w = x1 - x0;
    let mut y = full.top() + 44.0;
    let p = ui.painter().clone();
    logo_mark(ui, Rect::from_min_size(pos2(x0, y), vec2(40.0, 40.0)));
    y += 40.0 + 18.0;
    p.text(pos2(x0, y + lh(26.0) / 2.0), Align2::LEFT_CENTER, t("Налаштуймо Voice"), font_title(ui, 26.0), Palette::PAPER);
    y += lh(26.0) + 10.0;
    let intro = t("Voice розпізнає голос через AssemblyAI. Потрібен безкоштовний ключ.");
    let g = wrapped(ui, intro, font(13.0), Palette::ASH, w, 5, 2.0);
    let gh = g.size().y;
    p.galley(pos2(x0, y), g, Palette::ASH);
    y += gh + 30.0;
    // кроки
    y = step(ui, x0, x1, y, 1, t("Зареєструйся на AssemblyAI"), Some(t("Відкрити сайт")), || out.push(OnboardingAction::OpenSignup));
    y += 20.0;
    y = step(ui, x0, x1, y, 2, t("Скопіюй ключ на сторінці API Keys"), Some(t("Відкрити API Keys")), || out.push(OnboardingAction::OpenApiKeys));
    y += 20.0;
    y = step(ui, x0, x1, y, 3, t("Встав ключ сюди"), None, || {});
    y += 10.0;
    let field = Rect::from_min_size(pos2(x0 + 34.0, y), vec2(w - 34.0, 34.0));
    let focus = std::mem::take(&mut m.focus) && !m.snapshot;
    let resp = if m.checking {
        ui.add_enabled_ui(false, |ui| secure_field(ui, field, &mut m.key_input, t("Встав ключ (Ctrl+V)"), Id::unique("voice-onboarding-key"), false)).inner
    } else {
        secure_field(ui, field, &mut m.key_input, t("Встав ключ (Ctrl+V)"), Id::unique("voice-onboarding-key"), focus)
    };
    if resp.changed() {
        m.error = None;
    }
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    y += 34.0;
    if let Some(e) = m.error {
        y += 8.0;
        let g = wrapped(ui, t(e.text()), font(12.5), Palette::SIGNAL, w - 34.0, 3, 0.0);
        let gh = g.size().y;
        p.galley(pos2(x0 + 34.0, y), g, Palette::SIGNAL);
        y += gh;
    }
    // низ: «Перевірити й почати» і «Вийти з Voice»
    let by = (full.bottom() - 32.0 - 34.0).max(y + 20.0);
    let key: String = m.key_input.split_whitespace().collect();
    let left = Rect::from_min_size(pos2(x0, by), vec2(w * 0.7, 34.0));
    let mut bu = ui.new_child(UiBuilder::new().max_rect(left).layout(egui::Layout::left_to_right(egui::Align::Center)));
    if m.checking {
        primary_button_busy(&mut bu, t("Перевіряю…"), 34.0);
    } else {
        let can = !key.is_empty();
        let clicked = bu.add_enabled_ui(can, |ui| primary_button(ui, t("Перевірити й почати"), None, ph::CHECK, 34.0).clicked()).inner;
        if (clicked || enter) && can {
            out.push(OnboardingAction::Check(key));
        }
    }
    let qt = t("Вийти з Voice");
    let qw = 12.0 * 2.0 + text_width(ui, ph::POWER, &font_icon_bold(12.0)) + 7.0 + text_width(ui, qt, &font(12.5));
    let qr = Rect::from_min_size(pos2(x1 - qw, by + 3.0), vec2(qw, 28.0));
    if ghost_button(&mut ui.new_child(UiBuilder::new().max_rect(qr)), qt, ph::POWER, None, 28.0).clicked() {
        out.push(OnboardingAction::Quit);
    }
}

/// Крок: номер у кружечку, що зробити і (якщо є) кнопка-посилання — праворуч або, якщо не влазить, під текстом.
/// Повертає нижню межу.
#[allow(clippy::too_many_arguments)]
fn step(ui: &mut Ui, x0: f32, x1: f32, y: f32, n: u32, title: &str, button: Option<&str>, mut clicked: impl FnMut()) -> f32 {
    let p = ui.painter().clone();
    let tx = x0 + 34.0;
    let ft = font_semi(13.5);
    let title_w = text_width(ui, title, &ft);
    let bw = button.map(|b| 12.0 * 2.0 + text_width(ui, ph::ARROW_UP_RIGHT, &font_icon_bold(12.0)) + 7.0 + text_width(ui, b, &font(12.5)));
    let beside = bw.is_some_and(|bw| tx + title_w + 16.0 + bw <= x1);
    let row_h = if button.is_some() { 30.0 } else { 22.0 };
    let cy = y + row_h / 2.0;
    // номер
    let c = pos2(x0 + 12.0, cy);
    p.circle_filled(c, 12.0, op(Palette::AMBER, 0.14));
    p.circle_stroke(c, 11.5, Stroke::new(1.0, op(Palette::AMBER, 0.35)));
    p.text(c, Align2::CENTER_CENTER, n.to_string(), font_semi(12.5), Palette::AMBER);
    let g = one_line(ui, title, ft, op(Palette::PAPER, 0.95), x1 - tx);
    p.galley(pos2(tx, cy - g.size().y / 2.0), g, Palette::PAPER);
    let mut bottom = y + row_h;
    if let (Some(b), Some(bw)) = (button, bw) {
        let r = if beside {
            Rect::from_min_size(pos2(x1 - bw, cy - 15.0), vec2(bw, 30.0))
        } else {
            bottom = y + row_h + 8.0 + 30.0;
            Rect::from_min_size(pos2(tx, y + row_h + 8.0), vec2(bw, 30.0))
        };
        if ghost_button(&mut ui.new_child(UiBuilder::new().max_rect(r)), b, ph::ARROW_UP_RIGHT, None, 30.0).clicked() {
            clicked();
        }
    }
    bottom
}
