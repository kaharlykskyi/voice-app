//! «Звуки» — розділ вікна налаштувань (порт SoundsWindow.swift): кожен набір — рядок, як пресет у студійному
//! синтезаторі. Під назвою — чотири «пади» (старт, стоп, помилка, скасування): натиснув і почув; пад світиться,
//! поки звучить. Клік по рядку — обрати набір (і одразу почути старт, а за мить стоп). Угорі — гучність.
//! Клавіші (`sounds_keys`): ↑↓ — попередній/наступний набір (одразу звучить), пробіл чи Enter — послухати ще раз.
use super::history::{font_title, key_hint, soft_shadow};
use super::widgets::*;
use crate::i18n::{t, tf};
use crate::model::{sound_set, Cue, SoundSetInfo, SOUND_SETS};
use crate::theme::{op, Palette};
use egui::{pos2, vec2, Align2, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use egui_phosphor::{fill as phf, regular as ph};
use voice_core::time::mono_now;

/// Висота рядка набору (назва з описом, під ними — пади) і рядка «Без звуків».
const ROW_H: f32 = 80.0;
const ROW_OFF_H: f32 = 46.0;
/// Висота підказки клавіш унизу розділу.
pub const KEYS_H: f32 = 12.0 + 18.0 + 12.0;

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

/// Що натиснули — виконує програма після кадру.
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
}

/// Пояснення й гучність над списком.
pub fn sounds_header(ui: &mut Ui, st: &mut SoundsState, out: &mut Vec<SoundsAction>) {
    let w = ui.available_width();
    let desc = t("Натисни на звук, щоб послухати.");
    let g = wrapped(ui, desc, font(12.5), Palette::ASH, w.min(520.0), 3, 0.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, Palette::ASH);
    ui.add_space(14.0);
    // гучність: підпис, значок, повзунок, відсотки
    let (row, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
    let cy = row.center().y;
    let label = t("Гучність");
    let fl = font_semi(12.5);
    let lw = text_width(ui, label, &fl);
    let p = ui.painter().clone();
    p.text(pos2(row.left(), cy), Align2::LEFT_CENTER, label, fl, op(Palette::PAPER, 0.9));
    let ix = row.left() + lw + 14.0;
    p.text(pos2(ix, cy), Align2::LEFT_CENTER, phf::SPEAKER_NONE, font_icon_fill(11.5), Palette::ASH);
    let slider = Rect::from_min_size(pos2(ix + 20.0, cy - 10.0), vec2(200.0f32.min(w - lw - 90.0).max(80.0), 20.0));
    let (resp, v) = warm_track(ui, slider, Id::unique("voice-volume"), st.volume as f32, 0);
    if let Some(v) = v.map(f64::from) {
        if (v - st.volume).abs() > f64::EPSILON {
            st.volume = v;
            out.push(SoundsAction::Volume(v));
        }
    }
    if resp.drag_stopped() || resp.clicked() {
        out.push(SoundsAction::VolumeEnd);
        if st.selected != "off" {
            st.play(st.selected, Cue::Start, out);
        }
    }
    let pct = format!("{}%", (st.volume * 100.0).round() as i64);
    ui.painter().text(pos2(slider.right() + 14.0, cy), Align2::LEFT_CENTER, pct, font(12.0), op(Palette::PAPER, 0.85));
}

/// Список наборів (рядок за рядком у поточному `ui`). `snapshot` — без анімації (для перевірки вигляду).
pub fn sound_list(ui: &mut Ui, st: &mut SoundsState, snapshot: bool, out: &mut Vec<SoundsAction>) {
    if !snapshot {
        st.tick(ui.ctx(), out);
    }
    let time = if snapshot { 0.37 } else { ui.input(|i| i.time) };
    for (i, s) in SOUND_SETS.iter().enumerate() {
        if i > 0 {
            ui.add_space(4.0);
        }
        set_row(ui, *s, st, time, out);
    }
}

/// Рядок набору: точка, назва й опис, праворуч «Обрати» / «✓ Обрано»; під назвою — чотири пади.
fn set_row(ui: &mut Ui, s: SoundSetInfo, st: &mut SoundsState, time: f64, out: &mut Vec<SoundsAction>) {
    let w = ui.available_width();
    let off = s.id == "off";
    let (rect, _) = ui.allocate_exact_size(vec2(w, if off { ROW_OFF_H } else { ROW_H }), Sense::hover());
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
    let cy = rect.top() + 23.0;
    // точка
    let nc = pos2(rect.left() + 16.0 + 6.0, cy);
    if selected {
        soft_shadow(ui, Rect::from_center_size(nc, vec2(11.0, 11.0)), 5.5, op(Palette::AMBER, 0.8), 6.0, Vec2::ZERO);
        p.circle_filled(nc, 5.5, Palette::AMBER);
    } else {
        p.circle_stroke(nc, 5.5 - 0.8, Stroke::new(1.6, Palette::DIM));
    }
    // «Обрати» / «✓ Обрано»
    let right = rect.right() - 14.0;
    let choose_left = if selected {
        let ft = font_semi(12.5);
        let chosen = t("Обрано");
        let tw = text_width(ui, chosen, &ft);
        p.text(pos2(right, cy), Align2::RIGHT_CENTER, chosen, ft, Palette::AMBER);
        p.text(pos2(right - tw - 5.0, cy), Align2::RIGHT_CENTER, ph::CHECK, font_icon_bold(12.0), Palette::AMBER);
        right - tw - 5.0 - 14.0
    } else {
        let ft = font(12.5);
        let choose = t("Обрати");
        let bw = 14.0 + text_width(ui, choose, &ft) + 14.0;
        let br = Rect::from_min_size(pos2(right - bw, cy - 14.0), vec2(bw, 28.0));
        let b = ui.interact(br, Id::unique(("voice-set-choose", s.id)), Sense::click());
        let h = hover_t(ui, &b).max(hover);
        p.rect_filled(br, CornerRadius::same(14), op(Palette::PAPER, 0.06 + 0.05 * h));
        p.rect_stroke(br, CornerRadius::same(14), Stroke::new(1.0, op(Palette::PAPER, 0.08)), StrokeKind::Inside);
        p.text(br.center(), Align2::CENTER_CENTER, choose, ft, op(Palette::PAPER, 0.8 + 0.2 * h));
        if b.clicked() {
            st.choose(s.id, out);
        }
        br.left()
    };
    // назва й опис в одному рядку
    let tx = rect.left() + 16.0 + 12.0 + 14.0;
    let max_w = (choose_left - 12.0 - tx).max(40.0);
    let g = one_line(ui, t(s.title), font_title(ui, 17.0), Palette::PAPER, max_w);
    let tw = g.size().x;
    let gh = g.size().y;
    p.galley(pos2(tx, cy - gh / 2.0), g, Palette::PAPER);
    let nx = tx + tw + 10.0;
    if max_w - tw - 10.0 > 30.0 {
        let g = one_line(ui, t(s.note), font(12.0), Palette::ASH, max_w - tw - 10.0);
        let gh = g.size().y;
        p.galley(pos2(nx, cy - gh / 2.0 + 1.0), g, Palette::ASH);
    }
    // пади — під назвою
    if !off {
        let ft = font_semi(12.0);
        let mut x = tx;
        let py = rect.top() + 23.0 + 14.0 + 6.0;
        for cue in Cue::ALL {
            let title = t(cue.title());
            let pw = 11.0 + 10.0 + 6.0 + text_width(ui, title, &ft) + 11.0;
            let pr = Rect::from_min_size(pos2(x, py), vec2(pw, 28.0));
            let playing = st.playing == Some((s.id, cue));
            if pad(ui, pr, s.id, cue, playing, time).clicked() {
                st.play(s.id, cue, out);
            }
            x += pw + 6.0;
        }
    }
    if resp.clicked() {
        st.choose(s.id, out);
    }
}

/// Пад одного звуку: натиснув — звучить; поки звучить — світиться бурштином і «грає» стовпчиками.
fn pad(ui: &Ui, rect: Rect, set: &'static str, cue: Cue, playing: bool, time: f64) -> egui::Response {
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
            let bh = 3.0 + 7.0 * (0.5 + 0.5 * (time * 14.0 - i as f64 * 1.1).sin()) as f32;
            let x = ic.x - 4.5 + i as f32 * 3.5;
            let r = Rect::from_min_size(pos2(x, ic.y - bh / 2.0), vec2(2.0, bh));
            p.rect_filled(r, CornerRadius::same(1), Palette::SMOKE);
        }
    } else {
        p.text(ic, Align2::CENTER_CENTER, phf::PLAY, font_icon_fill(9.5), c);
    }
    let title = t(cue.title());
    p.text(pos2(rect.left() + 11.0 + 10.0 + 6.0, rect.center().y), Align2::LEFT_CENTER, title, font_semi(12.0), c);
    resp.on_hover_text(tf("Послухати: {0}", &[&crate::i18n::lower_first(title)]))
}

/// Підказка клавіш унизу розділу.
pub fn sounds_keys_hint(ui: &mut Ui, rect: Rect) {
    ui.painter().rect_filled(
        Rect::from_min_size(rect.min, vec2(rect.width(), 1.0)),
        CornerRadius::ZERO,
        op(Palette::PAPER, 0.06),
    );
    let cy = rect.top() + 12.0 + 9.0;
    let mut x = rect.left() + 30.0;
    for (k, label) in [("↑↓", t("інший набір")), (t("пробіл"), t("послухати ще раз")), ("Esc", t("закрити"))] {
        x = key_hint(ui, pos2(x, cy), k, label, 7.0) + 16.0;
    }
}

/// ↑↓ — інший набір (одразу звучить), пробіл чи Enter — обрати й послухати ще раз.
/// Викликати щокадру, поки показано розділ «Звуки». Esc обробляє власник вікна.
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
