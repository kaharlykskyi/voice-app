//! Вікно «Звуки» (порт SoundsWindow.swift): кожен набір — рядок, як пресет у студійному синтезаторі. Чотири «пади»
//! в рядку (старт, стоп, помилка, скасування) — натиснув і почув; пад світиться, поки звучить.
//! Клік по рядку — обрати набір (і одразу почути старт, а за мить стоп). Угорі — гучність.
//! Клавіші (`sounds_keys`): ↑↓ — попередній/наступний набір (одразу звучить), пробіл чи Enter — послухати ще раз.
//! Esc (закрити вікно) обробляє власник вікна.
use super::history::{font_title, install_title_font, key_hint, lh, soft_shadow, studio_backdrop};
use super::widgets::*;
use crate::model::{sound_set, Cue, SoundSetInfo, SOUND_SETS};
use crate::theme::{op, Palette};
use egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, Id, Layout, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2};
use egui_phosphor::{fill as phf, regular as ph};
use voice_core::time::mono_now;

/// Розмір вікна за замовчуванням і найменший (як на Mac).
pub const WINDOW_SIZE: Vec2 = Vec2::new(860.0, 760.0);
pub const MIN_SIZE: Vec2 = Vec2::new(780.0, 560.0);

const ROW_H: f32 = 63.0;
const KEYS_H: f32 = 12.0 + 18.0 + 12.0;

/// Стан вікна (як SoundLab у Swift).
#[derive(Clone, Debug)]
pub struct SoundsState {
    /// id обраного набору (як у settings.json)
    pub selected: &'static str,
    /// гучність 0…1
    pub volume: f64,
    /// який пад зараз світиться
    pub playing: Option<(&'static str, Cue)>,
    /// до якого mono_now() світиться
    pub playing_until: f64,
    /// «стоп» після «старту», коли обрали набір: (набір, коли)
    pending_stop: Option<(&'static str, f64)>,
}

impl SoundsState {
    pub fn new(selected: &str, volume: f64) -> Self {
        SoundsState {
            selected: sound_set(selected).id,
            volume: volume.clamp(0.0, 1.0),
            playing: None,
            playing_until: 0.0,
            pending_stop: None,
        }
    }

    /// Послухати звук: дія для програми і пад світиться (поки програма не скаже, скільки він триває, — 0,6 с).
    pub fn play(&mut self, set: &'static str, cue: Cue, out: &mut Vec<SoundsAction>) {
        out.push(SoundsAction::Audition(set, cue));
        self.playing = Some((set, cue));
        self.playing_until = mono_now() + 0.6;
    }

    /// Програма відтворила звук `Audition(set, cue)` і знає його тривалість (0 — нічого не прозвучало).
    /// Пад світиться стільки, скільки звучить (від 0,3 до 1,1 с), як на Mac. Необов'язково.
    pub fn sounding(&mut self, set: &str, cue: Cue, seconds: f64) {
        if self.playing.is_some_and(|(s, c)| s == set && c == cue) {
            if seconds > 0.0 {
                self.playing_until = mono_now() + seconds.clamp(0.3, 1.1);
            } else {
                self.playing = None;
            }
        }
    }

    /// Обрати набір і одразу почути: старт, за мить стоп.
    pub fn choose(&mut self, set: &'static str, out: &mut Vec<SoundsAction>) {
        self.pending_stop = None;
        self.selected = set;
        out.push(SoundsAction::Choose(set));
        if set == "off" {
            return;
        }
        self.play(set, Cue::Start, out);
        self.pending_stop = Some((set, mono_now() + 0.75));
    }

    /// Попередній / наступний набір.
    pub fn step(&mut self, d: i32, out: &mut Vec<SoundsAction>) {
        let i = SOUND_SETS.iter().position(|s| s.id == self.selected).unwrap_or(0) as i32;
        let next = (i + d).clamp(0, SOUND_SETS.len() as i32 - 1) as usize;
        self.choose(SOUND_SETS[next].id, out);
    }

    /// Відкладений «стоп» і згасання пада.
    fn tick(&mut self, ctx: &egui::Context, out: &mut Vec<SoundsAction>) {
        let now = mono_now();
        if let Some((set, at)) = self.pending_stop {
            if now >= at {
                self.pending_stop = None;
                if self.selected == set {
                    self.play(set, Cue::Stop, out);
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(at - now));
            }
        }
        if self.playing.is_some() {
            if now >= self.playing_until {
                self.playing = None;
            } else {
                ctx.request_repaint(); // стовпчики на паді «грають»
            }
        }
    }
}

/// Що натиснули у вікні — виконує програма після кадру.
#[derive(Clone, Debug, PartialEq)]
pub enum SoundsAction {
    /// відтворити звук `cue` набору (не міняючи вибору); можна відповісти `st.sounding(set, cue, секунди)`
    Audition(&'static str, Cue),
    /// обрано набір: застосувати й зберегти (звуки «старт» і «стоп» уже поставлено в чергу як Audition)
    Choose(&'static str),
    /// гучність змінюється (тягнуть повзунок): застосувати одразу, без збереження
    Volume(f64),
    /// повзунок відпустили: зберегти гучність (звук «старт» для проби вже в черзі як Audition)
    VolumeEnd,
    /// «‹ Назад»: закрити вікно й повернутися в налаштування панелі
    Back,
}

pub fn sounds_ui(ui: &mut Ui, st: &mut SoundsState, snapshot: bool, out: &mut Vec<SoundsAction>) {
    install_title_font(ui.ctx());
    if !snapshot {
        st.tick(ui.ctx(), out);
    }
    let full = ui.max_rect();
    studio_backdrop(ui, full);
    let header_bottom = header(ui, full, st, out);
    let keys_top = full.bottom() - KEYS_H;
    let list = Rect::from_min_max(pos2(full.left(), header_bottom + 18.0), pos2(full.right(), keys_top));
    let mut child = ui.new_child(UiBuilder::new().max_rect(list).layout(Layout::top_down(Align::Min)));
    child.set_clip_rect(list.intersect(ui.clip_rect()));
    let t = if snapshot { 0.37 } else { ui.input(|i| i.time) };
    let mut rows = |ui: &mut Ui| {
        for (i, s) in SOUND_SETS.iter().enumerate() {
            if i > 0 {
                ui.add_space(4.0);
            }
            set_row(ui, *s, st, t, out);
        }
    };
    if snapshot {
        rows(&mut child);
    } else {
        egui::ScrollArea::vertical().id_salt("voice-sound-sets").auto_shrink([false, false]).show(&mut child, |ui| {
            rows(ui);
            ui.add_space(12.0);
        });
    }
    keys(ui, Rect::from_min_max(pos2(full.left(), keys_top), full.max));
}

/// Шапка: «‹ Назад», «Звуки», пояснення; праворуч — гучність. Повертає нижню межу.
fn header(ui: &mut Ui, full: Rect, st: &mut SoundsState, out: &mut Vec<SoundsAction>) -> f32 {
    let x0 = full.left() + 30.0;
    let x1 = full.right() - 30.0;
    // на Mac тут місце під кнопки вікна (вікно без рамки); на Windows є звичайний заголовок — відступ менший
    let mut y = full.top() + if cfg!(windows) { 22.0 } else { 46.0 };
    let br = Rect::from_min_size(pos2(x0, y), vec2(140.0, 26.0));
    if back_button(&mut ui.new_child(UiBuilder::new().max_rect(br))).clicked() {
        out.push(SoundsAction::Back);
    }
    y += 26.0 + 6.0 + 4.0;
    let p = ui.painter().clone();
    p.text(pos2(x0, y + lh(30.0) / 2.0), Align2::LEFT_CENTER, "Звуки", font_title(ui, 30.0), Palette::PAPER);
    y += lh(30.0) + 6.0;
    let right_w = 11.0 + 10.0 + 150.0 + 10.0 + 38.0;
    let desc_w = 440.0f32.min(x1 - x0 - right_w - 20.0).max(160.0);
    let desc = "Натисни на звук, щоб почути його. Обраний набір звучить на початку й наприкінці диктовки, а також при помилці.";
    let g = wrapped(ui, desc, font(12.5), Palette::ASH, desc_w, 4, 0.0);
    let slot = g.rows.len().max(1) as f32 * lh(12.5);
    p.galley(pos2(x0, y + (slot - g.size().y) / 2.0), g, Palette::ASH);
    let bottom = y + slot;
    // гучність
    let cy = bottom - 2.0 - 10.0;
    p.text(pos2(x1, cy - 10.0 - 8.0 - lh(12.0) / 2.0), Align2::RIGHT_CENTER, "Гучність", font_semi(12.0), Palette::ASH);
    let pct = format!("{}%", (st.volume * 100.0).round() as i64);
    p.text(pos2(x1, cy), Align2::RIGHT_CENTER, pct, font(12.0), op(Palette::PAPER, 0.85));
    let slider = Rect::from_min_size(pos2(x1 - 38.0 - 10.0 - 150.0, cy - 10.0), vec2(150.0, 20.0));
    p.text(pos2(slider.left() - 10.0, cy), Align2::RIGHT_CENTER, phf::SPEAKER_NONE, font_icon_fill(11.5), Palette::ASH);
    warm_slider(ui, slider, st, out);
    bottom
}

/// Повзунок у кольорах Voice: темний жолоб, розжарена нитка, світла кулька.
fn warm_slider(ui: &mut Ui, rect: Rect, st: &mut SoundsState, out: &mut Vec<SoundsAction>) {
    let resp = ui.interact(rect, Id::unique("voice-volume"), Sense::click_and_drag());
    let w = rect.width().max(1.0);
    if resp.is_pointer_button_down_on() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let v = ((pos.x - rect.left()) / w).clamp(0.0, 1.0) as f64;
            if (v - st.volume).abs() > f64::EPSILON {
                st.volume = v;
                out.push(SoundsAction::Volume(v));
            }
        }
    }
    if resp.drag_stopped() || resp.clicked() {
        out.push(SoundsAction::VolumeEnd);
        if st.selected != "off" {
            st.play(st.selected, Cue::Start, out);
        }
    }
    let cy = rect.center().y;
    let track = Rect::from_min_max(pos2(rect.left(), cy - 2.0), pos2(rect.right(), cy + 2.0));
    ui.painter().rect_filled(track, CornerRadius::same(2), op(Palette::PAPER, 0.1));
    let fw = (w * st.volume as f32).max(4.0);
    let fill = Rect::from_min_size(track.min, vec2(fw, 4.0));
    gradient_rect(ui, fill, 2.0, "volume", &[Palette::EMBER, Palette::AMBER, Palette::FILAMENT], true);
    let kc = pos2(rect.left() + w * st.volume as f32, cy);
    soft_shadow(ui, Rect::from_center_size(kc, vec2(14.0, 14.0)), 7.0, op(Color32::BLACK, 0.4), 3.0, vec2(0.0, 1.0));
    ui.painter().circle_filled(kc, 7.0, Palette::PAPER);
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

/// Рядок набору: точка, назва й опис, чотири пади, «Обрати» / «✓ Обрано».
fn set_row(ui: &mut Ui, s: SoundSetInfo, st: &mut SoundsState, t: f64, out: &mut Vec<SoundsAction>) {
    let w = ui.available_width();
    let (outer, _) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::hover());
    let rect = outer.shrink2(vec2(18.0, 0.0));
    let resp = ui.interact(rect, Id::unique(("voice-set", s.id)), Sense::click());
    let hover = hover_t(ui, &resp);
    let selected = st.selected == s.id;
    let p = ui.painter().clone();
    if selected {
        gradient_rect(ui, rect, 14.0, "set-selected", &[op(Palette::AMBER, 0.16), op(Palette::AMBER, 0.04)], true);
        p.rect_stroke(rect, CornerRadius::same(14), Stroke::new(1.0, op(Palette::AMBER, 0.25)), StrokeKind::Inside);
    } else if hover > 0.0 {
        p.rect_filled(rect, CornerRadius::same(14), op(Palette::PAPER, 0.035 * hover));
    }
    let cy = rect.center().y;
    // точка
    let nc = pos2(rect.left() + 16.0 + 7.0, cy);
    if selected {
        soft_shadow(ui, Rect::from_center_size(nc, vec2(11.0, 11.0)), 5.5, op(Palette::AMBER, 0.8), 6.0, Vec2::ZERO);
        p.circle_filled(nc, 5.5, Palette::AMBER);
    } else {
        p.circle_stroke(nc, 5.5 - 0.8, Stroke::new(1.6, Palette::DIM));
    }
    // «Обрати» / «✓ Обрано»
    let right = rect.right() - 16.0;
    if selected {
        let ft = font_semi(12.5);
        let tw = text_width(ui, "Обрано", &ft);
        p.text(pos2(right, cy), Align2::RIGHT_CENTER, "Обрано", ft, Palette::AMBER);
        p.text(pos2(right - tw - 5.0, cy), Align2::RIGHT_CENTER, ph::CHECK, font_icon_bold(12.0), Palette::AMBER);
    } else {
        let ft = font(12.5);
        let bw = 14.0 + text_width(ui, "Обрати", &ft) + 14.0;
        let br = Rect::from_min_size(pos2(right - bw, cy - 14.0), vec2(bw, 28.0));
        let b = ui.interact(br, Id::unique(("voice-set-choose", s.id)), Sense::click());
        let h = hover_t(ui, &b).max(hover);
        p.rect_filled(br, CornerRadius::same(14), op(Palette::PAPER, 0.06 + 0.05 * h));
        p.rect_stroke(br, CornerRadius::same(14), Stroke::new(1.0, op(Palette::PAPER, 0.08)), StrokeKind::Inside);
        p.text(br.center(), Align2::CENTER_CENTER, "Обрати", ft, op(Palette::PAPER, 0.8 + 0.2 * h));
        if b.clicked() {
            st.choose(s.id, out);
        }
    }
    // пади — справа наліво від колонки «Обрати»
    let mut pads_left = right - 92.0;
    if s.id != "off" {
        let ft = font_semi(12.0);
        let mut x = right - 92.0 - 14.0;
        for cue in Cue::ALL.iter().rev() {
            let pw = 11.0 + 10.0 + 6.0 + text_width(ui, cue.title(), &ft) + 11.0;
            let pr = Rect::from_min_size(pos2(x - pw, cy - 14.0), vec2(pw, 28.0));
            let playing = st.playing == Some((s.id, *cue));
            if pad(ui, pr, s.id, *cue, playing, t).clicked() {
                st.play(s.id, *cue, out);
            }
            x -= pw + 6.0;
        }
        pads_left = x + 6.0;
    }
    // назва й опис
    let tx = rect.left() + 16.0 + 14.0 + 14.0;
    let max_w = (pads_left - 10.0 - tx).max(40.0);
    let block = lh(17.0) + 3.0 + lh(12.0) + 1.0;
    let top = cy - block / 2.0;
    let g = one_line(ui, s.title, font_title(ui, 17.0), Palette::PAPER, max_w);
    let gh = g.size().y;
    p.galley(pos2(tx, top + lh(17.0) / 2.0 + 0.5 - gh / 2.0), g, Palette::PAPER);
    let g = wrapped(ui, s.note, font(12.0), Palette::ASH, max_w, 2, 0.0);
    let gh = g.rows.first().map(|r| r.size.y).unwrap_or(0.0);
    p.galley(pos2(tx, top + lh(17.0) + 1.0 + 3.0 + lh(12.0) / 2.0 - gh / 2.0), g, Palette::ASH);
    if resp.clicked() {
        st.choose(s.id, out);
    }
}

/// Пад одного звуку: натиснув — звучить; поки звучить — світиться бурштином і «грає» стовпчиками.
fn pad(ui: &Ui, rect: Rect, set: &'static str, cue: Cue, playing: bool, t: f64) -> egui::Response {
    let resp = ui.interact(rect, Id::unique(("voice-pad", set, cue.title())), Sense::click());
    let h = hover_t(ui, &resp);
    let p = ui.painter();
    if playing {
        soft_shadow(ui, rect, 14.0, op(Palette::AMBER, 0.5), 10.0, Vec2::ZERO);
        gradient_rect(ui, rect, 14.0, "pad-playing", &[Palette::FILAMENT, Palette::AMBER], false);
    } else {
        p.rect_filled(rect, CornerRadius::same(14), op(Palette::PAPER, 0.06 + 0.05 * h));
        p.rect_stroke(rect, CornerRadius::same(14), Stroke::new(1.0, op(Palette::PAPER, 0.08)), StrokeKind::Inside);
    }
    let c = if playing { Palette::SMOKE } else { op(Palette::PAPER, 0.82 + 0.18 * h) };
    let ic = pos2(rect.left() + 11.0 + 5.0, rect.center().y);
    if playing {
        // три стовпчики, що «грають»
        for i in 0..3 {
            let bh = 3.0 + 7.0 * (0.5 + 0.5 * (t * 14.0 - i as f64 * 1.1).sin()) as f32;
            let x = ic.x - 4.5 + i as f32 * 3.5;
            let r = Rect::from_min_size(pos2(x, ic.y - bh / 2.0), vec2(2.0, bh));
            p.rect_filled(r, CornerRadius::same(1), Palette::SMOKE);
        }
    } else {
        p.text(ic, Align2::CENTER_CENTER, phf::PLAY, font_icon_fill(9.5), c);
    }
    p.text(pos2(rect.left() + 11.0 + 10.0 + 6.0, rect.center().y), Align2::LEFT_CENTER, cue.title(), font_semi(12.0), c);
    resp.on_hover_text(format!("Послухати: {}", cue.title().to_lowercase()))
}

fn keys(ui: &mut Ui, rect: Rect) {
    ui.painter().rect_filled(
        Rect::from_min_size(rect.min, vec2(rect.width(), 1.0)),
        CornerRadius::ZERO,
        op(Palette::PAPER, 0.06),
    );
    let cy = rect.top() + 12.0 + 9.0;
    let mut x = rect.left() + 30.0;
    for (k, label) in [("↑↓", "інший набір"), ("пробіл", "послухати ще раз"), ("Esc", "закрити")] {
        x = key_hint(ui, pos2(x, cy), k, label, 7.0) + 16.0;
    }
}

/// ↑↓ — інший набір (одразу звучить), пробіл чи Enter — обрати й послухати ще раз.
/// Викликати щокадру перед `sounds_ui`, поки вікно в фокусі. Esc обробляє власник вікна.
pub fn sounds_keys(ctx: &egui::Context, st: &mut SoundsState, out: &mut Vec<SoundsAction>) {
    use egui::{Key, Modifiers};
    if ctx.egui_wants_keyboard_input() {
        return;
    }
    let (down, up, again) = ctx.input_mut(|i| {
        let down = i.consume_key(Modifiers::NONE, Key::ArrowDown);
        let up = i.consume_key(Modifiers::NONE, Key::ArrowUp);
        let space = i.consume_key(Modifiers::NONE, Key::Space);
        let enter = i.consume_key(Modifiers::NONE, Key::Enter);
        (down, up, space || enter)
    });
    if down {
        st.step(1, out);
    }
    if up {
        st.step(-1, out);
    }
    if again {
        st.choose(st.selected, out);
    }
}
