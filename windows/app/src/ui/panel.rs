//! Панель Voice біля значка в треї — та сама, що на Mac під значком у смужці меню.
//! Угорі — стан і шестірня (відкриває вікно «Налаштування»); на сторінках — «‹ Назад» (і Esc). Далі остання
//! диктовка: текст книжковим шрифтом і кнопки «Копіювати» / «Вставити». Нижче — попередні диктовки (клік копіює),
//! історія, статистика, підказка клавіш, вихід. Залишок кредитів вводиться на окремій сторінці панелі.
//! Є нова версія — угорі бурштиновий блок: «Оновити» / «Що нового», відсотки завантаження, «Не вдалося оновити.».
use super::widgets::*;
use crate::i18n::{self, group, plural, t, tf, usd};
use crate::model::{Phase, TriggerKey, UpdateView};
use crate::theme::{op, Palette};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui};
use egui_phosphor::{fill as phf, regular as ph};
use std::collections::HashSet;
use voice_core::history::{EntryStatus, HistoryStore, FREE_CREDIT_USD};
use voice_core::settings::CreditCheck;
use voice_core::usage::{UsageStats, DAY_COUNT};

/// На Mac 360; тут трохи ширше — «Ctrl+Alt+C» довше за «⌃⌥C».
pub const WIDTH: f32 = 372.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Main,
    Stats,
    Credit,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Page::Main => "Voice",
            Page::Stats => t("Статистика і баланс"),
            Page::Credit => t("Залишок кредитів"),
        }
    }
    /// Куди веде «‹ Назад».
    pub fn parent(self) -> Page {
        match self {
            Page::Credit => Page::Stats,
            _ => Page::Main,
        }
    }
}

/// Що панель показує (стан програми).
#[derive(Clone, Debug, Default)]
pub struct PanelModel {
    pub phase: Phase,
    /// mono_now() початку запису
    pub rec_start: f64,
    pub mic_ok: bool,
    pub hotkey_ok: bool,
    pub trigger: Option<TriggerKey>,
    pub credit: Option<CreditCheck>,
    /// останні 6 символів ключа; None — ключа немає
    pub key_tail: Option<String>,
    pub copied_id: Option<String>,
    pub page: Page,
    pub credit_input: String,
    /// найбільша висота панелі (робоча область екрана); вміст вищий — прокручується. 0 — без обмеження
    pub max_height: f32,
    /// нова версія: блок угорі головної сторінки
    pub update: UpdateView,
    /// для перевірки вигляду: час замість живого таймера
    pub snapshot: bool,
}

impl PanelModel {
    fn trigger(&self) -> TriggerKey {
        self.trigger.unwrap_or(TriggerKey::RIGHT_ALT)
    }
}

/// Що натиснули в панелі — виконує програма після кадру.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Copy(String),
    Paste(String),
    Retry(String),
    OpenHistory(Option<String>),
    /// шестірня: вікно «Налаштування»
    OpenSettings,
    OpenDashboard,
    SaveCredit(f64),
    OpenPermissions,
    /// «Вставити ключ»: вікно налаштувань на ключі (поле заповнюється з буфера, якщо там ключ)
    EditKey,
    GetKey,
    /// «Оновити» / «Спробувати ще»
    Update,
    /// «Що нового» / «Завантажити вручну»: сторінка випуску
    UpdatePage,
    Stop,
    Cancel,
    Quit,
}

/// Що показує панель: розпізнані й нерозпізнані диктовки (без тиші, скасованих і тих, що ще йдуть).
pub fn takes(store: &HistoryStore, limit: usize) -> Vec<&voice_core::history::Entry> {
    store
        .entries
        .iter()
        .filter(|e| match e.status {
            EntryStatus::Pasted | EntryStatus::Copied | EntryStatus::Ready => e.has_text(),
            EntryStatus::Failed => true,
            _ => false,
        })
        .take(limit)
        .collect()
}

pub fn panel_ui(ui: &mut Ui, m: &mut PanelModel, store: &HistoryStore, retrying: &HashSet<String>, out: &mut Vec<Action>) {
    let full = ui.max_rect();
    ui.painter().rect_filled(full, CornerRadius::ZERO, Palette::SMOKE);
    ui.set_width(WIDTH);
    ui.vertical(|ui| {
        header(ui, m, out);
        // шапка 50 і низ 42 лишаються на місці; сторінка, вища за екран, прокручується
        let body = if m.max_height > 0.0 { (m.max_height - 92.0).max(200.0) } else { f32::INFINITY };
        egui::ScrollArea::vertical()
            .id_salt(("page", m.page as u8))
            .max_height(body)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(WIDTH);
                match m.page {
                    Page::Main => main_page(ui, m, store, retrying, out),
                    Page::Stats => stats_page(ui, m, store, out),
                    Page::Credit => credit_page(ui, m, out),
                }
            });
        footer(ui, m, out);
    });
}

fn pad(ui: &mut Ui, left: f32, right: f32, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.add_space(left);
        let w = ui.available_width() - right;
        ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), add);
    });
}

// MARK: - Шапка

fn header(ui: &mut Ui, m: &mut PanelModel, out: &mut Vec<Action>) {
    let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 50.0), Sense::hover());
    if m.page == Page::Main {
        logo_mark(ui, Rect::from_min_size(pos2(rect.left() + 16.0, rect.center().y - 10.0), vec2(20.0, 20.0)));
        ui.painter().text(
            pos2(rect.left() + 44.0, rect.center().y),
            Align2::LEFT_CENTER,
            "Voice",
            font_semi(13.5),
            Palette::PAPER,
        );
        let gear = Rect::from_min_size(pos2(rect.right() - 36.0, rect.center().y - 13.0), vec2(26.0, 26.0));
        let mut gear_ui = ui.new_child(egui::UiBuilder::new().max_rect(gear));
        if icon_button(&mut gear_ui, ph::GEAR_SIX, t("Налаштування")).clicked() {
            out.push(Action::OpenSettings);
        }
        status_chip(ui, m, rect.right() - 44.0, rect.center().y);
    } else {
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, m.page.title(), font_semi(13.5), Palette::PAPER);
        let br = Rect::from_min_size(pos2(rect.left() + 10.0, rect.center().y - 13.0), vec2(90.0, 26.0));
        let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(br));
        if back_button(&mut bu).clicked() {
            m.page = m.page.parent();
        }
    }
}

/// Стан праворуч у шапці: «Готовий» / «Записую 0:07» / «Розпізнаю…» / «Потрібен дозвіл» / «Немає ключа».
fn status_chip(ui: &mut Ui, m: &PanelModel, right: f32, cy: f32) {
    let need_perm = !m.mic_ok || !m.hotkey_ok;
    let need_key = m.key_tail.is_none() && m.phase == Phase::Idle;
    let label = if need_perm {
        t("Потрібен дозвіл").to_string()
    } else if need_key {
        t("Немає ключа").to_string()
    } else {
        match m.phase {
            Phase::Idle => t("Готовий").into(),
            Phase::Recording => {
                let s = if m.snapshot { 7.0 } else { voice_core::time::mono_now() - m.rec_start };
                tf("Записую {0}", &[&voice_core::text::clock(s)])
            }
            Phase::Transcribing => t("Розпізнаю…").into(),
        }
    };
    let f = font_semi(12.0);
    let w = 8.0 + 10.0 + 6.0 + text_width(ui, &label, &f) + 10.0;
    let rect = Rect::from_min_size(pos2(right - w, cy - 12.0), vec2(w, 24.0));
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(12), op(Palette::PAPER, 0.055));
    let dot = pos2(rect.left() + 13.0, cy);
    if need_perm || need_key {
        p.circle_filled(dot, 3.5, Palette::SIGNAL);
    } else {
        match m.phase {
            Phase::Idle => {
                glow(ui, Rect::from_center_size(dot, vec2(7.0, 7.0)), 3.5, op(Palette::AMBER, 0.8), 8.0, vec2(0.0, 0.0));
                ui.painter().circle_filled(dot, 3.5, Palette::AMBER);
            }
            Phase::Recording => pulse_dot(ui, dot, Palette::AMBER),
            Phase::Transcribing => spinner(ui, dot, 9.0, Palette::AMBER),
        }
        if m.phase == Phase::Recording && !m.snapshot {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        }
    }
    ui.painter().text(pos2(rect.left() + 24.0, cy), Align2::LEFT_CENTER, label, f, op(Palette::PAPER, 0.8));
}

// MARK: - Головна сторінка

fn main_page(ui: &mut Ui, m: &mut PanelModel, store: &HistoryStore, retrying: &HashSet<String>, out: &mut Vec<Action>) {
    let list = takes(store, 5);
    update_notice(ui, &m.update, out);
    if !m.mic_ok || !m.hotkey_ok {
        notice(
            ui,
            Palette::SIGNAL,
            if !m.mic_ok { t("Немає доступу до мікрофона") } else { t("Клавіші не слухаються") },
            if !m.mic_ok {
                t("Дозволь його в налаштуваннях системи.")
            } else {
                t("Перезапусти Voice.")
            },
            |ui, out| {
                if !m.mic_ok && ghost_button(ui, t("Відкрити налаштування"), ph::LOCK_OPEN, None, 28.0).clicked() {
                    out.push(Action::OpenPermissions);
                }
            },
            out,
        );
    }
    if m.key_tail.is_none() {
        notice(
            ui,
            Palette::SIGNAL,
            t("Немає ключа AssemblyAI"),
            t("Без нього Voice не розпізнає голос."),
            |ui, out| {
                ui.horizontal(|ui| {
                    if primary_button(ui, t("Вставити ключ"), None, phf::KEY, 28.0).clicked() {
                        out.push(Action::EditKey);
                    }
                    ui.add_space(8.0);
                    if ghost_button(ui, t("Отримати ключ"), ph::ARROW_UP_RIGHT, None, 28.0).clicked() {
                        out.push(Action::GetKey);
                    }
                });
            },
            out,
        );
    }
    if m.phase == Phase::Recording {
        pad(ui, 16.0, 16.0, |ui| {
            ui.horizontal(|ui| {
                if primary_button(ui, t("Зупинити"), Some(m.trigger().glyph), phf::STOP, 30.0).clicked() {
                    out.push(Action::Stop);
                }
                ui.add_space(8.0);
                if ghost_button(ui, t("Скасувати"), ph::X, Some("Esc"), 30.0).clicked() {
                    out.push(Action::Cancel);
                }
            });
            ui.add_space(14.0);
        });
    }
    if let Some(first) = list.first() {
        featured(ui, first, m.copied_id.as_deref() == Some(first.id.as_str()), retrying.contains(&first.id), out);
    } else {
        pad(ui, 16.0, 16.0, |ui| {
            let g = wrapped(ui, t("Тут з'явиться остання диктовка"), font_serif(15.0), op(Palette::PAPER, 0.92), ui.available_width(), 1, 0.0);
            let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
            ui.painter().galley(r.min, g, Palette::PAPER);
            ui.add_space(4.0);
            let s = tf("Двічі натисни {0} і говори.", &[&t(m.trigger().title)]);
            let g = wrapped(ui, &s, font(12.0), Palette::ASH, ui.available_width(), 3, 0.0);
            let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
            ui.painter().galley(r.min, g, Palette::ASH);
            ui.add_space(14.0);
        });
    }
    if list.len() > 1 {
        divider(ui, 16.0);
        ui.add_space(6.0);
        pad(ui, 6.0, 6.0, |ui| {
            for e in list.iter().skip(1) {
                if older_row(ui, e, m.copied_id.as_deref() == Some(e.id.as_str())).clicked() {
                    out.push(if e.has_text() { Action::Copy(e.id.clone()) } else { Action::OpenHistory(Some(e.id.clone())) });
                }
            }
        });
        ui.add_space(6.0);
    }
    divider(ui, 16.0);
    ui.add_space(6.0);
    pad(ui, 6.0, 6.0, |ui| {
        if nav_row(ui, t("Відкрити історію"), &summary(store), NavTail::Key("Ctrl+Alt+H")).clicked() {
            out.push(Action::OpenHistory(None));
        }
        let st = UsageStats::new(&store.entries, m.credit.as_ref(), voice_core::time::now());
        let sub = tf("≈ {0} з {1} · {2} записано", &[&usd(st.left), &usd(FREE_CREDIT_USD), &i18n::spoken(st.audio)]);
        if nav_row(ui, t("Статистика і баланс"), &sub, NavTail::Gauge(st.left_share())).clicked() {
            m.page = Page::Stats;
        }
    });
    ui.add_space(6.0);
}

/// Блок з поясненням і діями: червонуватий (немає дозволу, немає ключа) чи бурштиновий (нова версія).
fn notice(ui: &mut Ui, tint: Color32, title: &str, text: &str, actions: impl FnOnce(&mut Ui, &mut Vec<Action>), out: &mut Vec<Action>) {
    notice_box(ui, tint, title, |ui, w| {
        let g = wrapped(ui, text, font(12.0), Palette::ASH, w, 5, 0.0);
        let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
        ui.painter().galley(r.min, g, Palette::ASH);
        ui.add_space(10.0);
        actions(ui, out);
    });
}

/// Рамка блоку й заголовок кольору `tint`; решту (ширина всередині — другий аргумент) додає `body`.
fn notice_box(ui: &mut Ui, tint: Color32, title: &str, body: impl FnOnce(&mut Ui, f32)) {
    pad(ui, 16.0, 16.0, |ui| {
        let w = ui.available_width();
        let frame = egui::Frame::new()
            .inner_margin(12.0)
            .corner_radius(CornerRadius::same(10))
            .fill(op(tint, 0.08))
            .stroke(Stroke::new(1.0, op(tint, 0.25)));
        frame.show(ui, |ui| {
            ui.set_width(w - 24.0);
            let g = wrapped(ui, title, font_semi(13.0), tint, w - 24.0, 2, 0.0);
            let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
            ui.painter().galley(r.min, g, tint);
            ui.add_space(5.0);
            body(ui, w - 24.0);
        });
        ui.add_space(12.0);
    });
}

/// Рядок стану під заголовком блоку (сірий чи червоний).
fn status_line(ui: &mut Ui, text: &str, color: Color32, w: f32) {
    let g = wrapped(ui, text, font(12.0), color, w, 2, 0.0);
    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g, color);
}

/// Нова версія: «Оновити» / «Що нового»; завантаження з відсотками; «Встановлюю…»; збій і що робити далі.
fn update_notice(ui: &mut Ui, u: &UpdateView, out: &mut Vec<Action>) {
    let Some(v) = u.offered() else { return };
    notice_box(ui, Palette::AMBER, &tf("Є нова версія {0}", &[&v]), |ui, w| match u {
        UpdateView::Downloading(_, p) => {
            status_line(ui, &tf("Завантажую оновлення… {0}%", &[p]), Palette::ASH, w);
            ui.add_space(8.0);
            let (r, _) = ui.allocate_exact_size(vec2(w, 4.0), Sense::hover());
            credit_gauge(ui, r, *p as f64 / 100.0);
            ui.add_space(2.0);
        }
        UpdateView::Installing(_) => status_line(ui, t("Встановлюю…"), Palette::ASH, w),
        UpdateView::Failed(_) => {
            status_line(ui, t("Не вдалося оновити."), Palette::SIGNAL, w);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if primary_button(ui, t("Спробувати ще"), None, ph::ARROW_CLOCKWISE, 28.0).clicked() {
                    out.push(Action::Update);
                }
                ui.add_space(8.0);
                if ghost_button(ui, t("Завантажити вручну"), ph::ARROW_UP_RIGHT, None, 28.0).clicked() {
                    out.push(Action::UpdatePage);
                }
            });
        }
        _ => {
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                if primary_button(ui, t("Оновити"), None, ph::DOWNLOAD_SIMPLE, 28.0).clicked() {
                    out.push(Action::Update);
                }
                ui.add_space(8.0);
                if ghost_button(ui, t("Що нового"), ph::ARROW_UP_RIGHT, None, 28.0).clicked() {
                    out.push(Action::UpdatePage);
                }
            });
        }
    });
}

fn summary(store: &HistoryStore) -> String {
    let nb = '\u{a0}';
    let takes = |n: i64| format!("{}{nb}{}", group(n), plural(n, "диктовка", "диктовки", "диктовок"));
    let with_text: Vec<_> = store.entries.iter().filter(|e| e.has_text() && e.status != EntryStatus::Discarded).collect();
    let today_date = voice_core::time::now().date_naive();
    let today: Vec<_> = with_text.iter().filter(|e| e.ts.date_naive() == today_date).collect();
    if !today.is_empty() {
        let w: i64 = today.iter().map(|e| e.words() as i64).sum();
        let words = format!("{}{nb}{}", group(w), plural(w, "слово", "слова", "слів"));
        return tf("Сьогодні {0}, {1}", &[&takes(today.len() as i64), &words]);
    }
    if with_text.is_empty() {
        t("Диктовок ще немає").into()
    } else {
        tf("Усього {0}", &[&takes(with_text.len() as i64)])
    }
}

/// «Не розпізналось: немає зв'язку» — причина зберігається українською, показується перекладеною.
pub fn failed_line(e: &voice_core::history::Entry) -> String {
    let why = t(e.error.as_deref().unwrap_or("невідома причина"));
    tf("Не розпізналось: {0}", &[&i18n::lower_first(why)])
}

/// Остання диктовка: коли й де, текст, дії.
fn featured(ui: &mut Ui, e: &voice_core::history::Entry, copied: bool, retrying: bool, out: &mut Vec<Action>) {
    pad(ui, 16.0, 16.0, |ui| {
        let w = ui.available_width();
        let (row, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
        let p = ui.painter();
        let time = i18n::hm(&e.ts);
        let ft = font_semi(12.0);
        let tw = text_width(ui, &time, &ft);
        p.text(pos2(row.left(), row.center().y), Align2::LEFT_CENTER, &time, ft, Palette::FILAMENT);
        let ix = row.left() + tw + 12.0;
        app_icon(ui, Rect::from_min_size(pos2(ix, row.center().y - 7.0), vec2(14.0, 14.0)), e.app_bundle.as_deref());
        let right = if e.has_text() { i18n::words(e.words() as i64) } else { voice_core::text::clock(e.audio_s.round()) };
        let fr = font(11.5);
        let rw = text_width(ui, &right, &fr);
        ui.painter().text(pos2(row.right(), row.center().y), Align2::RIGHT_CENTER, &right, fr, Palette::ASH);
        let name = e.app_name.clone().unwrap_or_else(|| t("Невідома програма").into());
        let g = one_line(ui, &name, font(12.0), Palette::ASH, (row.right() - rw - 8.0) - (ix + 20.0));
        ui.painter().galley(pos2(ix + 20.0, row.center().y - g.size().y / 2.0), g, Palette::ASH);
        ui.add_space(7.0);
        if e.has_text() {
            let t = e.text.as_deref().unwrap_or("").replace('\n', " ");
            let g = wrapped(ui, t.trim(), font_serif(15.0), op(Palette::PAPER, 0.95), w, 3, 3.0);
            let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y), Sense::hover());
            ui.painter().galley(r.min, g, Palette::PAPER);
        } else {
            let reason = failed_line(e);
            let g = wrapped(ui, &reason, font_semi(13.0), Palette::SIGNAL, w, 3, 0.0);
            let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y), Sense::hover());
            ui.painter().galley(r.min, g, Palette::SIGNAL);
            ui.add_space(3.0);
            let note = if e.has_audio() { t("Запис збережено, можна спробувати ще.") } else { t("Запису вже немає.") };
            let g = wrapped(ui, note, font(12.0), Palette::ASH, w, 2, 0.0);
            let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y), Sense::hover());
            ui.painter().galley(r.min, g, Palette::ASH);
        }
        ui.add_space(13.0);
        ui.horizontal(|ui| {
            if e.has_text() {
                let (title, icon, key) = if copied { (t("Скопійовано"), ph::CHECK, None) } else { (t("Копіювати"), ph::COPY, Some("Ctrl+Alt+C")) };
                // довші підписи іншою мовою: якщо дві кнопки не влазять, у «Вставити» без підказки клавіш
                let full = button_width(ui, true, t("Копіювати"), Some("Ctrl+Alt+C"), ph::COPY, 30.0)
                    + 8.0
                    + button_width(ui, false, t("Вставити"), Some("Ctrl+Alt+V"), ph::CURSOR_TEXT, 30.0);
                let paste_key = (full <= w).then_some("Ctrl+Alt+V");
                if primary_button(ui, title, key, icon, 30.0).clicked() {
                    out.push(Action::Copy(e.id.clone()));
                }
                ui.add_space(8.0);
                if ghost_button(ui, t("Вставити"), ph::CURSOR_TEXT, paste_key, 30.0).clicked() {
                    out.push(Action::Paste(e.id.clone()));
                }
            } else {
                if e.has_audio() {
                    let title = if retrying { t("Розпізнаю…") } else { t("Спробувати ще") };
                    if primary_button(ui, title, None, ph::ARROW_CLOCKWISE, 30.0).clicked() && !retrying {
                        out.push(Action::Retry(e.id.clone()));
                    }
                    ui.add_space(8.0);
                }
                if ghost_button(ui, t("В історії"), ph::CLOCK, None, 30.0).clicked() {
                    out.push(Action::OpenHistory(Some(e.id.clone())));
                }
            }
        });
        ui.add_space(14.0);
    });
}

/// Значок програми, куди диктували (на Windows — з .exe; поки немає — пунктирний квадрат).
pub fn app_icon(ui: &Ui, rect: Rect, bundle: Option<&str>) {
    if let Some(tex) = bundle.and_then(|b| crate::icons::app_icon(ui.ctx(), b)) {
        ui.painter().image(tex, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
    } else {
        ui.painter().rect_stroke(
            rect.shrink(1.5),
            CornerRadius::same(3),
            Stroke::new(1.0, Palette::ASH),
            StrokeKind::Inside,
        );
    }
}

/// Попередня диктовка одним рядком: час і початок тексту. Клік — скопіювати (нерозпізнана — відкрити в історії).
fn older_row(ui: &mut Ui, e: &voice_core::history::Entry, copied: bool) -> egui::Response {
    let w = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
    let h = hover_t(ui, &r);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), op(Palette::PAPER, 0.055 * h));
    let y = rect.center().y;
    p.text(pos2(rect.left() + 10.0, y), Align2::LEFT_CENTER, i18n::hm(&e.ts), font_semi(11.5), Palette::ASH);
    let x = rect.left() + 56.0;
    let maxw = rect.right() - 10.0 - x;
    if copied {
        p.text(pos2(x, y), Align2::LEFT_CENTER, format!("{}  {}", ph::CHECK, t("Скопійовано")), font_semi(12.5), Palette::AMBER);
    } else if e.has_text() {
        let g = one_line(ui, e.text.as_deref().unwrap_or(""), font_serif(13.5), op(Palette::PAPER, 0.8 + 0.17 * h), maxw);
        ui.painter().galley(pos2(x, y - g.size().y / 2.0), g, Palette::PAPER);
    } else {
        let g = one_line(ui, &failed_line(e), font(12.5), Palette::SIGNAL, maxw);
        ui.painter().galley(pos2(x, y - g.size().y / 2.0), g, Palette::SIGNAL);
    }
    r.on_hover_text(if e.has_text() { t("Скопіювати") } else { t("Відкрити в історії") })
}

enum NavTail<'a> {
    Key(&'a str),
    Gauge(f64),
}

/// Рядок «Відкрити історію» / «Статистика і баланс».
fn nav_row(ui: &mut Ui, title: &str, sub: &str, tail: NavTail) -> egui::Response {
    let w = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(vec2(w, 46.0), Sense::click());
    let h = hover_t(ui, &r);
    ui.painter().rect_filled(rect, CornerRadius::same(9), op(Palette::PAPER, 0.055 * h));
    let x = rect.left() + 10.0;
    ui.painter().text(pos2(x, rect.top() + 14.0), Align2::LEFT_CENTER, title, font_semi(13.0), op(Palette::PAPER, 0.9 + 0.1 * h));
    let tail_w = match tail {
        NavTail::Key(k) => {
            let kr = Rect::from_min_size(pos2(rect.right() - 10.0 - (text_width(ui, k, &font_semi(10.5)) + 12.0), rect.center().y - 9.0), vec2(text_width(ui, k, &font_semi(10.5)) + 12.0, 18.0));
            let mut ku = ui.new_child(egui::UiBuilder::new().max_rect(kr));
            keycap(&mut ku, k);
            kr.width() + 18.0
        }
        NavTail::Gauge(share) => {
            ui.painter().text(pos2(rect.right() - 10.0, rect.center().y), Align2::RIGHT_CENTER, ph::CARET_RIGHT, font_icon_bold(11.0), Palette::ASH);
            credit_gauge(ui, Rect::from_min_size(pos2(rect.right() - 74.0, rect.center().y - 2.5), vec2(44.0, 5.0)), share);
            90.0
        }
    };
    let g = one_line(ui, sub, font(11.5), Palette::ASH, rect.width() - 20.0 - tail_w);
    ui.painter().galley(pos2(x, rect.top() + 31.0 - g.size().y / 2.0), g, Palette::ASH);
    r
}

// MARK: - Залишок (замість системного діалогу Mac)

fn credit_page(ui: &mut Ui, m: &mut PanelModel, out: &mut Vec<Action>) {
    ui.add_space(4.0);
    pad(ui, 16.0, 16.0, |ui| {
        let w = ui.available_width();
        let g = wrapped(ui, t("Перепиши число з кабінету, наприклад 49,72."), font(12.0), Palette::ASH, w, 4, 0.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y), Sense::hover());
        ui.painter().galley(r.min, g, Palette::ASH);
        ui.add_space(12.0);
        let resp = ui.add(egui::TextEdit::singleline(&mut m.credit_input).font(font(13.0)).desired_width(w).margin(vec2(10.0, 8.0)));
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            let v = voice_core::text::parse_usd(&m.credit_input);
            if (primary_button(ui, t("Зберегти"), None, ph::CHECK, 30.0).clicked() || enter) && v.is_some() {
                out.push(Action::SaveCredit(v.unwrap_or(0.0)));
            }
            ui.add_space(8.0);
            if ghost_button(ui, t("Кабінет AssemblyAI"), ph::ARROW_UP_RIGHT, None, 30.0).clicked() {
                out.push(Action::OpenDashboard);
            }
        });
        ui.add_space(18.0);
    });
}

// MARK: - Статистика

fn stats_page(ui: &mut Ui, m: &mut PanelModel, store: &HistoryStore, out: &mut Vec<Action>) {
    let st = UsageStats::new(&store.entries, m.credit.as_ref(), voice_core::time::now());
    ui.add_space(2.0);
    pad(ui, 16.0, 16.0, |ui| {
        let w = ui.available_width();
        // залишок: велике число, «нитка» розжарення і на скільки ще годин вистачить
        let (card, _) = ui.allocate_exact_size(vec2(w, 118.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(card, CornerRadius::same(12), op(Palette::PAPER, 0.04));
        p.rect_stroke(card, CornerRadius::same(12), Stroke::new(1.0, op(Palette::PAPER, 0.08)), StrokeKind::Inside);
        let x = card.left() + 14.0;
        p.text(pos2(x, card.top() + 20.0), Align2::LEFT_CENTER, t("ЗАЛИШОК КРЕДИТІВ"), font_semi(10.5), Palette::ASH);
        let checked =
            st.checked_at.map(|d| tf("звірено {0}", &[&d.format("%d.%m, %H:%M")])).unwrap_or_else(|| t("рахує Voice").into());
        p.text(pos2(card.right() - 14.0, card.top() + 20.0), Align2::RIGHT_CENTER, checked, font(10.5), Palette::DIM);
        let big = usd(st.left);
        let fb = font_semi(34.0);
        let bw = text_width(ui, &big, &fb);
        ui.painter().text(pos2(x, card.top() + 54.0), Align2::LEFT_CENTER, &big, fb, Palette::AMBER);
        ui.painter().text(pos2(x + bw + 7.0, card.top() + 60.0), Align2::LEFT_CENTER, tf("з {0}", &[&usd(FREE_CREDIT_USD)]), font_semi(13.0), Palette::ASH);
        credit_gauge(ui, Rect::from_min_size(pos2(x, card.top() + 80.0), vec2(card.width() - 28.0, 6.0)), st.left_share());
        ui.painter().text(pos2(x, card.top() + 101.0), Align2::LEFT_CENTER, tf("Витрачено {0}", &[&usd(st.spent)]), font(11.5), Palette::ASH);
        ui.painter().text(
            pos2(card.right() - 14.0, card.top() + 101.0),
            Align2::RIGHT_CENTER,
            tf("вистачить на ~{0} год диктовки", &[&group(st.hours_left())]),
            font(11.5),
            Palette::ASH,
        );
        ui.add_space(16.0);
        // плитки
        let tw = (w - 8.0) / 2.0;
        let tiles = [
            (phf::WAVEFORM, i18n::spoken(st.audio), t("записано").to_string()),
            (phf::CHAT_TEXT, group(st.takes), plural(st.takes, "диктовка", "диктовки", "диктовок")),
            (ph::CURSOR_TEXT, group(st.words), plural(st.words, "слово", "слова", "слів")),
            (phf::GAUGE, st.pace().map(|p| p.to_string()).unwrap_or_else(|| "0".into()), t("слів за хвилину").to_string()),
        ];
        for rowi in 0..2 {
            let (row, _) = ui.allocate_exact_size(vec2(w, 72.0), Sense::hover());
            for col in 0..2 {
                let (icon, value, label) = &tiles[rowi * 2 + col];
                let r = Rect::from_min_size(pos2(row.left() + col as f32 * (tw + 8.0), row.top()), vec2(tw, 72.0));
                let p = ui.painter();
                p.rect_filled(r, CornerRadius::same(10), op(Palette::PAPER, 0.045));
                p.rect_stroke(r, CornerRadius::same(10), Stroke::new(1.0, op(Palette::PAPER, 0.07)), StrokeKind::Inside);
                p.text(pos2(r.left() + 11.0, r.top() + 17.0), Align2::LEFT_CENTER, *icon, font_icon_fill(12.0), Palette::AMBER);
                p.text(pos2(r.left() + 11.0, r.top() + 38.0), Align2::LEFT_CENTER, value, font_semi(17.0), op(Palette::PAPER, 0.95));
                p.text(pos2(r.left() + 11.0, r.top() + 58.0), Align2::LEFT_CENTER, label, font(11.0), Palette::ASH);
            }
            if rowi == 0 {
                ui.add_space(8.0);
            }
        }
        ui.add_space(16.0);
        // два тижні
        let (hr, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
        ui.painter().text(pos2(hr.left(), hr.center().y), Align2::LEFT_CENTER, t("Два тижні"), font_semi(12.5), op(Palette::PAPER, 0.9));
        ui.painter().text(
            pos2(hr.right(), hr.center().y),
            Align2::RIGHT_CENTER,
            tf("сьогодні {0}", &[&i18n::spoken(st.days[DAY_COUNT - 1])]),
            font(11.5),
            Palette::ASH,
        );
        ui.add_space(7.0);
        let (cr, _) = ui.allocate_exact_size(vec2(w, 52.0), Sense::hover());
        let peak = st.days.iter().cloned().fold(1.0_f64, f64::max);
        let bw = (w - 4.0 * (DAY_COUNT as f32 - 1.0)) / DAY_COUNT as f32;
        for (i, v) in st.days.iter().enumerate() {
            let today = i == DAY_COUNT - 1;
            let h = if *v > 0.0 { (52.0 * (*v / peak) as f32).max(4.0) } else { 3.0 };
            let r = Rect::from_min_size(pos2(cr.left() + i as f32 * (bw + 4.0), cr.bottom() - h), vec2(bw, h));
            if *v > 0.0 {
                if today {
                    glow(ui, r, 2.5, op(Palette::AMBER, 0.55), 10.0, vec2(0.0, 0.0));
                    gradient_rect(ui, r, 2.5, "day-today", &[Palette::FILAMENT, Palette::AMBER], false);
                } else {
                    gradient_rect(ui, r, 2.5, "day", &[op(Palette::AMBER, 0.8), op(Palette::EMBER, 0.55)], false);
                }
            } else {
                ui.painter().rect_filled(r, CornerRadius::same(2), op(Palette::PAPER, 0.08));
            }
        }
        ui.add_space(7.0);
        let (lr, _) = ui.allocate_exact_size(vec2(w, 14.0), Sense::hover());
        let first = voice_core::time::now() - chrono::Duration::days(DAY_COUNT as i64 - 1);
        ui.painter().text(pos2(lr.left(), lr.center().y), Align2::LEFT_CENTER, first.format("%d.%m").to_string(), font(10.5), Palette::DIM);
        ui.painter().text(pos2(lr.right(), lr.center().y), Align2::RIGHT_CENTER, t("сьогодні"), font(10.5), Palette::DIM);
        ui.add_space(16.0);
        // ліміти
        let (tr, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
        ui.painter().text(pos2(tr.left(), tr.center().y), Align2::LEFT_CENTER, t("Ліміти"), font_semi(12.5), op(Palette::PAPER, 0.9));
        ui.add_space(8.0);
        let limits = [
            (ph::GIFT, tf("{0} дають один раз, вони не згорають.", &[&usd(FREE_CREDIT_USD)])),
            (ph::LIGHTNING, t("Записи довші за 2 хв розпізнаються після кінця.").to_string()),
            (ph::TIMER, t("До 10 хв на одну диктовку.").to_string()),
            (ph::TAG, tf("Dictation: {0} за годину звуку.", &[&usd(0.62)])),
        ];
        for (icon, text) in limits {
            let g = wrapped(ui, &text, font(11.5), op(Palette::PAPER, 0.75), w - 22.0, 3, 0.0);
            let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y), Sense::hover());
            ui.painter().text(pos2(r.left() + 7.0, r.top() + 8.0), Align2::CENTER_CENTER, icon, font_icon_bold(11.0), op(Palette::AMBER, 0.85));
            ui.painter().galley(pos2(r.left() + 22.0, r.top()), g, Palette::PAPER);
            ui.add_space(8.0);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ghost_button(ui, t("Кабінет AssemblyAI"), ph::ARROW_UP_RIGHT, None, 30.0).clicked() {
                out.push(Action::OpenDashboard);
            }
            ui.add_space(8.0);
            if ghost_button(ui, t("Ввести залишок"), ph::PENCIL_SIMPLE, None, 30.0).clicked() {
                m.credit_input = format!("{:.2}", st.left).replace('.', if i18n::lang() == i18n::Lang::En { "." } else { "," });
                m.page = Page::Credit;
            }
        });
        ui.add_space(16.0);
    });
}

// MARK: - Низ

fn footer(ui: &mut Ui, m: &PanelModel, out: &mut Vec<Action>) {
    let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 42.0), Sense::hover());
    ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(WIDTH, 1.0)), CornerRadius::ZERO, op(Palette::PAPER, 0.07));
    let g = m.trigger().glyph;
    let mut inner = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_max(pos2(rect.left() + 16.0, rect.top()), pos2(rect.right() - 10.0, rect.bottom())))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let label = |ui: &mut Ui, t: &str| {
        let f = font(11.5);
        let w = text_width(ui, t, &f);
        let (r, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
        ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, t, f, Palette::ASH);
    };
    keycap(&mut inner, &format!("{g} {g}"));
    inner.add_space(6.0);
    label(&mut inner, t("почати"));
    inner.add_space(12.0);
    keycap(&mut inner, g);
    inner.add_space(6.0);
    label(&mut inner, t("стоп"));
    inner.add_space(12.0);
    keycap(&mut inner, "Esc");
    inner.add_space(6.0);
    label(&mut inner, t("скасувати"));
    let qr = Rect::from_min_size(pos2(rect.right() - 36.0, rect.center().y - 13.0), vec2(26.0, 26.0));
    let mut qu = ui.new_child(egui::UiBuilder::new().max_rect(qr));
    if quit_button(&mut qu).clicked() {
        out.push(Action::Quit);
    }
}
