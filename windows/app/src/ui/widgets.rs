//! Спільні частини інтерфейсу — ті самі, що у Swift-версії: кнопки-капсули, клавіші-підказки, перемикач,
//! логотип, крутилка, пульсуюча крапка, датчик кредитів. Малюються вручну, щоб виглядати так само, як на Mac.
use crate::i18n::t;
use crate::theme::{op, semibold, Palette};
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Id, Rect, Response, Sense, Shape, Stroke, StrokeKind,
    TextureHandle, TextureId, Ui, Vec2,
};
use egui_phosphor::regular as ph;

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn font_semi(size: f32) -> FontId {
    FontId::new(size, semibold())
}
pub fn font_serif(size: f32) -> FontId {
    FontId::new(size, crate::theme::serif())
}
pub fn font_icon(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("phosphor".into()))
}
pub fn font_icon_fill(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("phosphor-fill".into()))
}
pub fn font_icon_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("phosphor-bold".into()))
}

/// Ширина тексту в точках.
pub fn text_width(ui: &Ui, s: &str, f: &FontId) -> f32 {
    ui.painter().layout_no_wrap(s.to_string(), f.clone(), Color32::WHITE).size().x
}

/// Плавне 0→1 при наведенні (як анімація hover у SwiftUI).
pub fn hover_t(ui: &Ui, r: &Response) -> f32 {
    ui.ctx().animate_bool_with_time(r.id.with("hover"), r.hovered(), 0.12)
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

// MARK: - Градієнти

/// Текстура-градієнт (кешується в пам'яті egui): кольори рівномірно вздовж осі.
pub fn gradient_texture(ui: &Ui, name: &str, colors: &[Color32], horizontal: bool) -> TextureId {
    let id = Id::unique(("voice-gradient", name));
    if let Some(h) = ui.ctx().data(|d| d.get_temp::<TextureHandle>(id)) {
        return h.id();
    }
    let n = 128usize;
    let mut px: Vec<Color32> = Vec::with_capacity(n);
    for i in 0..n {
        let u = i as f32 / (n - 1) as f32 * (colors.len() - 1) as f32;
        let k = (u.floor() as usize).min(colors.len() - 2);
        px.push(lerp_color(colors[k], colors[k + 1], u - k as f32));
    }
    let size = if horizontal { [n, 1] } else { [1, n] };
    let img = egui::ColorImage::new(size, px);
    let h = ui.ctx().load_texture(format!("grad-{name}"), img, egui::TextureOptions::LINEAR);
    let tid = h.id();
    ui.ctx().data_mut(|d| d.insert_temp(id, h));
    tid
}

/// Заокруглений прямокутник із градієнтом (згори вниз або зліва направо).
pub fn gradient_rect(ui: &Ui, rect: Rect, radius: f32, name: &str, colors: &[Color32], horizontal: bool) {
    let tex = gradient_texture(ui, name, colors, horizontal);
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    ui.painter().add(
        egui::epaint::RectShape::filled(rect, CornerRadius::from(radius), Color32::WHITE).with_texture(tex, uv),
    );
}

/// М'яке сяйво/тінь навколо прямокутника.
pub fn glow(ui: &Ui, rect: Rect, radius: f32, color: Color32, blur: f32, offset: Vec2) {
    let s = egui::epaint::Shadow {
        offset: [offset.x.round() as i8, offset.y.round() as i8],
        blur: blur.round().clamp(0.0, 255.0) as u8,
        spread: 0,
        color,
    };
    ui.painter().add(s.as_shape(rect, CornerRadius::from(radius)));
}

// MARK: - Кнопки

/// Головна кнопка: бурштинова капсула з темним текстом і клавішею-підказкою.
pub fn primary_button(ui: &mut Ui, title: &str, key: Option<&str>, icon: &str, height: f32) -> Response {
    let small = height < 32.0;
    let fi = font_icon_bold(if small { 12.0 } else { 13.0 });
    let ft = font_semi(if small { 12.5 } else { 13.0 });
    let fk = font_semi(if small { 10.0 } else { 10.5 });
    let pad = if small { 13.0 } else { 16.0 };
    let gap = if small { 7.0 } else { 8.0 };
    let wi = text_width(ui, icon, &fi);
    let wt = text_width(ui, title, &ft);
    let wk = key.map(|k| text_width(ui, k, &fk) + 8.0);
    let w = pad * 2.0 + wi + gap + wt + wk.map(|k| gap + k).unwrap_or(0.0);
    let (rect, r) = ui.allocate_exact_size(vec2(w, height), Sense::click());
    let h = hover_t(ui, &r);
    let radius = height / 2.0;
    glow(ui, rect.translate(vec2(0.0, 3.0)), radius, op(Palette::AMBER, 0.25 + 0.25 * h), 8.0 + 4.0 * h, Vec2::ZERO);
    gradient_rect(ui, rect, radius, "primary", &[Palette::FILAMENT, Palette::AMBER], false);
    let p = ui.painter();
    let c = Palette::SMOKE;
    let mut x = rect.left() + pad;
    p.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, icon, fi, c);
    x += wi + gap;
    p.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, title, ft, c);
    x += wt + gap;
    if let (Some(k), Some(kw)) = (key, wk) {
        let kr = Rect::from_min_size(pos2(x, rect.center().y - 8.5), vec2(kw, 17.0));
        p.rect_filled(kr, CornerRadius::same(4), op(Palette::SMOKE, 0.14));
        p.text(kr.center(), Align2::CENTER_CENTER, k, fk, c);
    }
    r
}

/// Ширина головної (`primary`) чи другорядної кнопки — щоб вирішити, чи влізуть дві поруч.
pub fn button_width(ui: &Ui, primary: bool, title: &str, key: Option<&str>, icon: &str, height: f32) -> f32 {
    let small = height < 32.0;
    let (fi, ft, fk, pad, gap) = if primary {
        (font_icon_bold(if small { 12.0 } else { 13.0 }), font_semi(if small { 12.5 } else { 13.0 }), font_semi(if small { 10.0 } else { 10.5 }), if small { 13.0 } else { 16.0 }, if small { 7.0 } else { 8.0 })
    } else {
        (font_icon_bold(if small { 12.0 } else { 12.5 }), font(12.5), font_semi(10.0), if small { 12.0 } else { 14.0 }, 7.0)
    };
    let wk = key.map(|k| text_width(ui, k, &fk) + 8.0);
    pad * 2.0 + text_width(ui, icon, &fi) + gap + text_width(ui, title, &ft) + wk.map(|k| gap + k).unwrap_or(0.0)
}

/// Кнопка для незворотних дій: червона капсула (видалити записи, видалити Voice).
pub fn danger_button(ui: &mut Ui, title: &str, icon: &str, height: f32) -> Response {
    let fi = font_icon_bold(12.0);
    let ft = font_semi(12.5);
    let (pad, gap) = (13.0, 7.0);
    let wi = text_width(ui, icon, &fi);
    let wt = text_width(ui, title, &ft);
    let (rect, r) = ui.allocate_exact_size(vec2(pad * 2.0 + wi + gap + wt, height), Sense::click());
    let h = hover_t(ui, &r);
    let radius = height / 2.0;
    glow(ui, rect.translate(vec2(0.0, 3.0)), radius, op(Palette::SIGNAL, 0.2 + 0.2 * h), 8.0 + 4.0 * h, Vec2::ZERO);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::from(radius), lerp_color(Palette::SIGNAL, Palette::FILAMENT, 0.12 * h));
    p.text(pos2(rect.left() + pad, rect.center().y), Align2::LEFT_CENTER, icon, fi, Palette::SMOKE);
    p.text(pos2(rect.left() + pad + wi + gap, rect.center().y), Align2::LEFT_CENTER, title, ft, Palette::SMOKE);
    r
}

/// Другорядна кнопка: напівпрозора капсула з обведенням.
pub fn ghost_button(ui: &mut Ui, title: &str, icon: &str, key: Option<&str>, height: f32) -> Response {
    let small = height < 32.0;
    let fi = font_icon_bold(if small { 12.0 } else { 12.5 });
    let ft = font(12.5);
    let fk = font_semi(10.0);
    let pad = if small { 12.0 } else { 14.0 };
    let gap = 7.0;
    let wi = text_width(ui, icon, &fi);
    let wt = text_width(ui, title, &ft);
    let wk = key.map(|k| text_width(ui, k, &fk) + 8.0);
    let w = pad * 2.0 + wi + gap + wt + wk.map(|k| gap + k).unwrap_or(0.0);
    let (rect, r) = ui.allocate_exact_size(vec2(w, height), Sense::click());
    let h = hover_t(ui, &r);
    let radius = height / 2.0;
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::from(radius), op(Palette::PAPER, 0.06 + 0.05 * h));
    p.rect_stroke(rect, CornerRadius::from(radius), Stroke::new(1.0, op(Palette::PAPER, 0.08)), StrokeKind::Inside);
    let c = op(Palette::PAPER, 0.85 + 0.15 * h);
    let mut x = rect.left() + pad;
    p.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, icon, fi, c);
    x += wi + gap;
    p.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, title, ft, c);
    x += wt + gap;
    if let (Some(k), Some(kw)) = (key, wk) {
        let kr = Rect::from_min_size(pos2(x, rect.center().y - 8.5), vec2(kw, 17.0));
        p.rect_filled(kr, CornerRadius::same(4), op(Palette::PAPER, 0.07));
        p.text(kr.center(), Align2::CENTER_CENTER, k, fk, Palette::ASH);
    }
    r
}

/// Кругла кнопка зі значком (шестірня в шапці).
pub fn icon_button(ui: &mut Ui, icon: &str, help: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let h = hover_t(ui, &r);
    let p = ui.painter();
    p.circle_filled(rect.center(), 13.0, op(Palette::PAPER, 0.08 * h));
    p.text(rect.center(), Align2::CENTER_CENTER, icon, font_icon(15.0), op(Palette::PAPER, 0.6 + 0.35 * h));
    r.on_hover_text(help)
}

/// «‹ Назад» — на попередню сторінку панелі (або з вікна — назад у панель).
pub fn back_button(ui: &mut Ui) -> Response {
    let fi = font_icon_bold(11.5);
    let ft = font_semi(12.5);
    let wi = text_width(ui, ph::CARET_LEFT, &fi);
    let back = t("Назад");
    let wt = text_width(ui, back, &ft);
    let w = 8.0 + wi + 4.0 + wt + 10.0;
    let (rect, r) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
    let h = hover_t(ui, &r);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(13), op(Palette::PAPER, 0.06 + 0.04 * h));
    let c = op(Palette::PAPER, 0.85 + 0.15 * h);
    p.text(pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, ph::CARET_LEFT, fi, c);
    p.text(pos2(rect.left() + 8.0 + wi + 4.0, rect.center().y), Align2::LEFT_CENTER, back, ft, c);
    r.on_hover_text(back)
}

/// Вимикач (вийти з Voice): кружечок, на наведення червоніє.
pub fn quit_button(ui: &mut Ui) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let h = hover_t(ui, &r);
    let p = ui.painter();
    p.circle_filled(rect.center(), 13.0, op(Palette::PAPER, 0.07 * h));
    let c = lerp_color(op(Palette::PAPER, 0.55), Palette::SIGNAL, h);
    p.text(rect.center(), Align2::CENTER_CENTER, ph::POWER, font_icon_bold(14.0), c);
    r.on_hover_text(t("Вийти з Voice"))
}

/// Клавіша-підказка: «Alt Alt», «Esc», «Ctrl+Alt+H».
pub fn keycap(ui: &mut Ui, text: &str) -> Response {
    let f = font_semi(10.5);
    let w = text_width(ui, text, &f) + 12.0;
    let (rect, r) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(5), op(Palette::PAPER, 0.07));
    p.rect_stroke(rect, CornerRadius::same(5), Stroke::new(1.0, op(Palette::PAPER, 0.12)), StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, text, f, op(Palette::PAPER, 0.8));
    r
}

/// Перемикач з кількох варіантів: бурштинова плашка перебігає під обраний. Повертає id нового вибору.
pub fn segmented(ui: &mut Ui, id: &str, options: &[(&str, &str)], selected: &str) -> Option<String> {
    segmented_click(ui, id, options, selected).filter(|s| s != selected)
}

/// Те саме, але повертає й клік по вже обраному (вигляд смужки: показати її ще раз).
pub fn segmented_click(ui: &mut Ui, id: &str, options: &[(&str, &str)], selected: &str) -> Option<String> {
    let w = ui.available_width();
    let h = 30.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(15), op(Palette::PAPER, 0.05));
    p.rect_stroke(rect, CornerRadius::same(15), Stroke::new(1.0, op(Palette::PAPER, 0.08)), StrokeKind::Inside);
    let inner = rect.shrink(2.0);
    let n = options.len().max(1) as f32;
    let cell = (inner.width() - 2.0 * (n - 1.0)) / n;
    let idx = options.iter().position(|o| o.0 == selected).unwrap_or(0) as f32;
    let target = inner.left() + idx * (cell + 2.0);
    let x = ui.ctx().animate_value_with_time(Id::unique(("seg", id)), target, 0.22);
    let pill = Rect::from_min_size(pos2(x, inner.top()), vec2(cell, inner.height()));
    p.rect_filled(pill, CornerRadius::from(inner.height() / 2.0), Palette::AMBER);
    let mut picked = None;
    for (i, (oid, title)) in options.iter().enumerate() {
        let cr = Rect::from_min_size(pos2(inner.left() + i as f32 * (cell + 2.0), inner.top()), vec2(cell, inner.height()));
        let r = ui.interact(cr, Id::unique(("seg-cell", id, i)), Sense::click());
        let on = *oid == selected;
        let color = if on { Palette::SMOKE } else { op(Palette::PAPER, if r.hovered() { 0.9 } else { 0.75 }) };
        p.text(cr.center(), Align2::CENTER_CENTER, *title, font_semi(12.0), color);
        if r.clicked() {
            picked = Some(oid.to_string());
        }
    }
    picked
}

/// Рядок-кнопка в налаштуваннях: значок, назва, подробиця праворуч і шеврон.
pub fn field_button(ui: &mut Ui, icon: &str, title: &str, detail: &str, warn: bool) -> Response {
    let w = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
    let h = hover_t(ui, &r);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(16), op(Palette::PAPER, 0.05 + 0.035 * h));
    p.rect_stroke(rect, CornerRadius::same(16), Stroke::new(1.0, op(Palette::PAPER, 0.08)), StrokeKind::Inside);
    let tint = if warn { Palette::SIGNAL } else { Palette::AMBER };
    let y = rect.center().y;
    p.text(pos2(rect.left() + 12.0, y), Align2::LEFT_CENTER, icon, font_icon_fill(13.0), tint);
    let tc = if warn { Palette::SIGNAL } else { op(Palette::PAPER, 0.92) };
    p.text(pos2(rect.left() + 32.0, y), Align2::LEFT_CENTER, title, font_semi(12.5), tc);
    p.text(pos2(rect.right() - 12.0, y), Align2::RIGHT_CENTER, ph::CARET_RIGHT, font_icon_bold(11.0), Palette::ASH);
    p.text(pos2(rect.right() - 28.0, y), Align2::RIGHT_CENTER, detail, font(11.5), Palette::ASH);
    r
}

pub fn divider(ui: &mut Ui, inset: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter().rect_filled(
        Rect::from_min_max(pos2(rect.left() + inset, rect.top()), pos2(rect.right() - inset, rect.bottom())),
        CornerRadius::ZERO,
        op(Palette::PAPER, 0.07),
    );
}

// MARK: - Знаки й індикатори

/// Логотип Voice: бурштиновий квадрат із заокругленням і п'ятьма темними смужками голосу.
pub fn logo_mark(ui: &Ui, rect: Rect) {
    let s = rect.width();
    gradient_rect(ui, rect, s * 0.28, "logo", &[Palette::FILAMENT, Palette::AMBER, Palette::EMBER], false);
    let hs = [0.35, 0.7, 1.0, 0.62, 0.32];
    let bw = s * 0.085;
    let gap = s * 0.07;
    let total = bw * 5.0 + gap * 4.0;
    let mut x = rect.center().x - total / 2.0;
    for h in hs {
        let bh = s * 0.5 * h;
        let r = Rect::from_min_size(pos2(x, rect.center().y - bh / 2.0), vec2(bw, bh));
        ui.painter().rect_filled(r, CornerRadius::from(bw / 2.0), op(Palette::SMOKE, 0.85));
        x += bw + gap;
    }
}

/// Крутилка: дуга 70 %, що обертається.
pub fn spinner(ui: &Ui, center: egui::Pos2, size: f32, tint: Color32) {
    let t = ui.input(|i| i.time);
    let a0 = (t * 400.0).rem_euclid(360.0).to_radians() as f32;
    let r = size / 2.0;
    let n = 24;
    let pts: Vec<egui::Pos2> = (0..=n)
        .map(|i| {
            let a = a0 + (i as f32 / n as f32) * 0.7 * std::f32::consts::TAU;
            pos2(center.x + r * a.cos(), center.y + r * a.sin())
        })
        .collect();
    ui.painter().add(Shape::line(pts, Stroke::new(1.8, tint)));
    ui.ctx().request_repaint();
}

/// Пульсуюча крапка (іде запис).
pub fn pulse_dot(ui: &Ui, center: egui::Pos2, tint: Color32) {
    let t = ui.input(|i| i.time);
    let k = (0.5 + 0.5 * (t * 4.0).sin()) as f32;
    let r = Rect::from_center_size(center, vec2(9.0, 9.0));
    glow(ui, r, 4.5, op(tint, 0.8 * k), 10.0, Vec2::ZERO);
    ui.painter().circle_filled(center, 4.5, op(tint, 0.5 + 0.5 * k));
    ui.ctx().request_repaint();
}

/// Скільки кредитів лишилось: розжарена нитка на темному жолобі.
pub fn credit_gauge(ui: &Ui, rect: Rect, share: f64) {
    let p = ui.painter();
    let radius = rect.height() / 2.0;
    p.rect_filled(rect, CornerRadius::from(radius), op(Palette::PAPER, 0.08));
    let w = (rect.width() * share.clamp(0.0, 1.0) as f32).max(rect.height());
    let fill = Rect::from_min_size(rect.min, vec2(w, rect.height()));
    glow(ui, fill, radius, op(Palette::AMBER, 0.6), 8.0, Vec2::ZERO);
    gradient_rect(ui, fill, radius, "gauge", &[Palette::EMBER, Palette::AMBER, Palette::FILAMENT], true);
}

/// Текст одним рядком, обрізаний «…» по ширині.
pub fn one_line(ui: &Ui, text: &str, f: FontId, color: Color32, max_w: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.replace('\n', " ").trim().to_string(), f, color);
    job.wrap = egui::text::TextWrapping { max_width: max_w, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    ui.painter().layout_job(job)
}

/// Текст до `rows` рядків з «…» в кінці.
pub fn wrapped(ui: &Ui, text: &str, f: FontId, color: Color32, max_w: f32, rows: usize, line_gap: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_string(),
        egui::TextFormat { font_id: f, color, line_height: None, ..Default::default() },
    );
    if line_gap > 0.0 {
        let base = ui.fonts_mut(|fo| fo.row_height(&job.sections[0].format.font_id));
        job.sections[0].format.line_height = Some(base + line_gap);
    }
    job.wrap = egui::text::TextWrapping { max_width: max_w, max_rows: rows, break_anywhere: false, overflow_character: Some('…') };
    ui.painter().layout_job(job)
}

// MARK: - Поля, повзунок, підтвердження

/// Поле для ключа: темна заокруглена рамка (бурштинова, коли в полі курсор) і текст крапками.
/// `focus` — поставити в поле курсор. Повертає відповідь самого поля (Enter — `lost_focus` + Enter).
pub fn secure_field(ui: &mut Ui, rect: Rect, text: &mut String, hint: &str, id: Id, focus: bool) -> Response {
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(9), op(Palette::SMOKE, 0.7));
    let border = if focused { op(Palette::AMBER, 0.6) } else { op(Palette::PAPER, 0.1) };
    p.rect_stroke(rect, CornerRadius::same(9), Stroke::new(1.0, border), StrokeKind::Inside);
    let fe = font(13.0);
    let eh = ui.fonts_mut(|f| f.row_height(&fe));
    let cy = rect.center().y;
    let er = Rect::from_min_max(pos2(rect.left() + 12.0, cy - eh / 2.0), pos2(rect.right() - 12.0, cy + eh / 2.0));
    let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(er).layout(egui::Layout::top_down(egui::Align::Min)));
    cu.spacing_mut().interact_size.y = eh;
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .password(true)
        .frame(egui::Frame::NONE)
        .font(fe)
        .text_color(Palette::PAPER)
        .hint_text(egui::RichText::new(hint).color(op(Palette::ASH, 0.8)))
        .desired_width(er.width())
        .margin(vec2(0.0, 0.0));
    let resp = cu.add(edit);
    if focus {
        resp.request_focus();
    }
    resp
}

/// Повзунок у кольорах Voice: темний жолоб, розжарена нитка, світла кулька; `ticks` > 1 — поділки.
/// Повертає відповідь і нове значення 0…1, поки повзунок тягнуть чи клікають.
pub fn warm_track(ui: &mut Ui, rect: Rect, id: Id, value: f32, ticks: usize) -> (Response, Option<f32>) {
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    let w = rect.width().max(1.0);
    let mut picked = None;
    if resp.is_pointer_button_down_on() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            picked = Some(((pos.x - rect.left()) / w).clamp(0.0, 1.0));
        }
    }
    let v = picked.unwrap_or(value).clamp(0.0, 1.0);
    let cy = rect.center().y;
    let track = Rect::from_min_max(pos2(rect.left(), cy - 2.0), pos2(rect.right(), cy + 2.0));
    ui.painter().rect_filled(track, CornerRadius::same(2), op(Palette::PAPER, 0.1));
    if ticks > 1 {
        for i in 0..ticks {
            let x = rect.left() + w * i as f32 / (ticks - 1) as f32;
            ui.painter().rect_filled(
                Rect::from_center_size(pos2(x, cy + 8.0), vec2(1.0, 4.0)),
                CornerRadius::ZERO,
                op(Palette::PAPER, 0.18),
            );
        }
    }
    let fw = (w * v).max(4.0);
    let fill = Rect::from_min_size(track.min, vec2(fw, 4.0));
    gradient_rect(ui, fill, 2.0, "volume", &[Palette::EMBER, Palette::AMBER, Palette::FILAMENT], true);
    let kc = pos2(rect.left() + w * v, cy);
    glow(ui, Rect::from_center_size(kc + vec2(0.0, 1.0), vec2(14.0, 14.0)), 7.0, op(Color32::BLACK, 0.4), 6.0, Vec2::ZERO);
    ui.painter().circle_filled(kc, 7.0, Palette::PAPER);
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (resp, picked)
}

/// Підтвердження незворотної дії: пояснення червоним і дві кнопки. Some(true) — так, Some(false) — скасувати.
pub fn confirm_row(ui: &mut Ui, text: &str, yes: &str) -> Option<bool> {
    let w = ui.available_width();
    let g = wrapped(ui, text, font(12.0), Palette::SIGNAL, w, 5, 0.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, Palette::SIGNAL);
    ui.add_space(10.0);
    let mut answer = None;
    ui.horizontal(|ui| {
        if danger_button(ui, yes, ph::TRASH, 30.0).clicked() {
            answer = Some(true);
        }
        ui.add_space(8.0);
        if ghost_button(ui, t("Скасувати"), ph::X, None, 30.0).clicked() {
            answer = Some(false);
        }
    });
    answer
}

/// Головна кнопка, поки триває перевірка: та сама капсула, приглушена, з крутилкою замість значка; не натискається.
pub fn primary_button_busy(ui: &mut Ui, title: &str, height: f32) -> Response {
    let ft = font_semi(13.0);
    let (pad, gap) = (16.0, 8.0);
    let wt = text_width(ui, title, &ft);
    let (rect, r) = ui.allocate_exact_size(vec2(pad * 2.0 + 12.0 + gap + wt, height), Sense::hover());
    let radius = height / 2.0;
    gradient_rect(ui, rect, radius, "primary-busy", &[op(Palette::FILAMENT, 0.55), op(Palette::AMBER, 0.55)], false);
    spinner(ui, pos2(rect.left() + pad + 6.0, rect.center().y), 11.0, Palette::SMOKE);
    ui.painter().text(pos2(rect.left() + pad + 12.0 + gap, rect.center().y), Align2::LEFT_CENTER, title, ft, Palette::SMOKE);
    r
}
