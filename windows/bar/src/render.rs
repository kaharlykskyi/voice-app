//! Кадр смужки — функція від моделі й часу, як `BarFrame`/`BarPainter` у Bar.swift.
//! Малює в tiny-skia Pixmap (RGBA, premultiplied), поза капсулою й тінню — прозоро.
//!
//! Усі розміри всередині — у pt відносно центру капсули; `ts` переводить їх у пікселі
//! (масштаб екрана × масштаб анімації + зсув). Розмиття (тінь, сяйво, світіння ліній) рахується
//! на масці, для великих радіусів — у зменшеній роздільності, тому кадр 460×96 pt @2x займає частки мілісекунди.
use crate::blur::blur_mask;
use crate::icons::{draw_icon, rrect};
use crate::model::{
    BarModel, BarState, BarStyle, LevelHistory, SpectrumTape, CAPSULE_BOTTOM, CAPSULE_H, CAPSULE_SIDE,
    TEXT_SIZE, TIMER_SIZE,
};
use crate::palette::{clamp01, colors, ease_out, glow, Rgb};
use crate::text::{Fonts, PlacedGlyph, Weight};
use ab_glyph::{Font, OutlineCurve};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use tiny_skia::{
    FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

/// Куди прив'язаний текст по горизонталі.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Anchor {
    Leading,
    Trailing,
}

struct GlyphBitmap {
    left: i32,
    top: i32,
    w: usize,
    h: usize,
    cov: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphKey {
    face: u8,
    id: u16,
    size: u32,
    /// зсув у чвертях пікселя по x і y
    sub: (u8, u8),
}

/// Чим зафарбувати розмиту маску.
enum Fill<'a> {
    Solid(Rgb),
    /// горизонтальний градієнт: рівномірні кольори від x0 до x1 (pt, у системі `ts`)
    HGradient(&'a [Rgb], f32, f32),
}

/// Малювальник кадрів. Тримає кеш гліфів і робочі буфери, тож краще мати один на вікно.
pub struct BarRenderer {
    glyphs: HashMap<GlyphKey, Option<GlyphBitmap>>,
    fonts_id: usize,
    layout: Vec<PlacedGlyph>,
    mask: Vec<u8>,
    tmp: Vec<u8>,
    clip: Clip,
}

impl Default for BarRenderer {
    fn default() -> Self {
        BarRenderer::new()
    }
}

/// Де центр капсули (pt) у полотні `w`×`h` pt: як на Mac — 24 pt від низу до капсули, по центру
/// по горизонталі; у низькому полотні — посередині.
pub fn default_center(w: f32, h: f32) -> (f32, f32) {
    (w / 2.0, (h - CAPSULE_BOTTOM - CAPSULE_H / 2.0).max(h / 2.0))
}

/// Де центр капсули (pt) у полотні `w`×`h` pt для місця смужки (`m.place`, як capsuleCenter у Bar.swift):
/// капсула тулиться до того краю екрана, де обрано смужку; у кутку її бік стоїть на місці, а ширина
/// змінюється в бік середини. Внизу посередині — те саме, що [`default_center`].
pub fn place_center(m: &BarModel, t: f64, w: f32, h: f32) -> (f32, f32) {
    let (cx, cy) = default_center(w, h);
    let half = m.width(t) / 2.0;
    let x = match m.place.column() {
        c if c < 0 => CAPSULE_SIDE + half,
        c if c > 0 => w - CAPSULE_SIDE - half,
        _ => cx,
    };
    let y = if m.place.top() { (CAPSULE_BOTTOM + CAPSULE_H / 2.0).min(h / 2.0) } else { cy };
    (x, y)
}

thread_local! {
    static RENDERER: RefCell<BarRenderer> = RefCell::new(BarRenderer::new());
}

/// Кадр у момент `t`: нове полотно `width_px`×`height_px`, `scale` — пікселів на pt (1.0, 1.25, 2.0…).
/// Капсула стоїть, як на Mac (див. [`place_center`]). Для 60 к/с краще [`BarRenderer::render_into`].
pub fn render(model: &BarModel, t: f64, width_px: u32, height_px: u32, scale: f32) -> Pixmap {
    RENDERER.with(|r| r.borrow_mut().render(model, t, width_px, height_px, scale))
}

impl BarRenderer {
    pub fn new() -> BarRenderer {
        BarRenderer {
            glyphs: HashMap::new(),
            fonts_id: 0,
            layout: Vec::new(),
            mask: Vec::new(),
            tmp: Vec::new(),
            clip: Clip::default(),
        }
    }

    /// Кадр у новому полотні.
    pub fn render(
        &mut self,
        model: &BarModel,
        t: f64,
        width_px: u32,
        height_px: u32,
        scale: f32,
    ) -> Pixmap {
        let mut pm = Pixmap::new(width_px.max(1), height_px.max(1)).expect("pixmap size");
        self.render_into(model, t, &mut pm, scale);
        pm
    }

    /// Кадр у готовому полотні (очищує його); капсула — у [`place_center`].
    pub fn render_into(&mut self, model: &BarModel, t: f64, pm: &mut Pixmap, scale: f32) {
        let c = place_center(model, t, pm.width() as f32 / scale, pm.height() as f32 / scale);
        self.render_into_at(model, t, pm, scale, c);
    }

    /// Кадр у готовому полотні з центром капсули в `center` (pt).
    pub fn render_into_at(
        &mut self,
        m: &BarModel,
        t: f64,
        pm: &mut Pixmap,
        scale: f32,
        center: (f32, f32),
    ) {
        pm.fill(tiny_skia::Color::TRANSPARENT);
        let fonts = m.fonts().clone();
        let fid = Arc::as_ptr(&fonts) as usize;
        if fid != self.fonts_id || self.glyphs.len() > 2000 {
            self.glyphs.clear();
            self.fonts_id = fid;
        }
        let look = m.look(t);
        if look.alpha <= 0.0 || scale.is_nan() || scale <= 0.0 {
            return;
        }
        let k = scale * look.scale;
        let base = Transform::from_row(
            k,
            0.0,
            0.0,
            k,
            scale * (center.0 + look.dx),
            scale * (center.1 + look.dy),
        );
        let mut p = Painter {
            r: self,
            pm,
            fonts: &fonts,
            m,
            t,
            base,
        };
        p.paint();
        if look.alpha < 1.0 {
            // прозорість усієї смужки (як .opacity у SwiftUI) — premultiplied, тож множимо всі канали
            let a = (look.alpha * 255.0 + 0.5) as u32;
            for v in pm.data_mut() {
                *v = div255(*v as u32 * a) as u8;
            }
        }
    }
}

struct Painter<'a> {
    r: &'a mut BarRenderer,
    pm: &'a mut Pixmap,
    fonts: &'a Fonts,
    m: &'a BarModel,
    t: f64,
    base: Transform,
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Option<Rect> {
    Rect::from_xywh(x, y, w.max(0.001), h.max(0.001))
}

fn solid(c: Rgb, a: f32) -> Paint<'static> {
    let mut p = Paint {
        anti_alias: true,
        ..Default::default()
    };
    p.set_color(c.alpha(a));
    p
}

fn round_stroke(w: f32) -> Stroke {
    Stroke {
        width: w,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}

/// Накладає маску покриття (`cov` — останній байт кожного пікселя з `bpp`) кольором на полотно.
#[allow(clippy::too_many_arguments)]
pub(crate) fn blend_coverage(
    pm: &mut Pixmap,
    cov: &[u8],
    w: usize,
    h: usize,
    bpp: usize,
    ox: i32,
    oy: i32,
    color: Rgb,
    alpha: f32,
) {
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    let x0 = ox.max(0);
    let x1 = (ox + w as i32).min(pw);
    let y0 = oy.max(0);
    let y1 = (oy + h as i32).min(ph);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let col = rgb8(color);
    let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
    let data = pm.data_mut();
    for y in y0..y1 {
        let src_row = (y - oy) as usize * w;
        let dst_row = (y * pw) as usize;
        for x in x0..x1 {
            let c = cov[(src_row + (x - ox) as usize) * bpp + bpp - 1] as u32;
            if c == 0 {
                continue;
            }
            let i = (dst_row + x as usize) * 4;
            blend8(&mut data[i..i + 4], col, (c * a) >> 8);
        }
    }
}

/// x / 255 з округленням (x ≤ 255·255).
#[inline]
fn div255(x: u32) -> u32 {
    let x = x + 128;
    (x + (x >> 8)) >> 8
}

/// Source-over одного пікселя цілими: колір (не premultiplied), прозорість 0…255.
#[inline]
fn blend8(d: &mut [u8], c: [u8; 3], a: u32) {
    if a == 0 {
        return;
    }
    if a >= 255 {
        d[0] = c[0];
        d[1] = c[1];
        d[2] = c[2];
        d[3] = 255;
        return;
    }
    let ia = 255 - a;
    d[0] = div255(c[0] as u32 * a + d[0] as u32 * ia) as u8;
    d[1] = div255(c[1] as u32 * a + d[1] as u32 * ia) as u8;
    d[2] = div255(c[2] as u32 * a + d[2] as u32 * ia) as u8;
    d[3] = (a + div255(d[3] as u32 * ia)) as u8;
}

fn rgb8(c: Rgb) -> [u8; 3] {
    [
        (c.r * 255.0 + 0.5) as u8,
        (c.g * 255.0 + 0.5) as u8,
        (c.b * 255.0 + 0.5) as u8,
    ]
}

fn map_rect(ts: Transform, r: Rect) -> (f32, f32, f32, f32) {
    let xa = r.left() * ts.sx + ts.tx;
    let xb = r.right() * ts.sx + ts.tx;
    let ya = r.top() * ts.sy + ts.ty;
    let yb = r.bottom() * ts.sy + ts.ty;
    (xa.min(xb), ya.min(yb), xa.max(xb), ya.max(yb))
}

fn grad_color(stops: &[Rgb], u: f32) -> Rgb {
    let u = u.clamp(0.0, 1.0);
    if stops.len() == 1 {
        return stops[0];
    }
    let f = u * (stops.len() - 1) as f32;
    let i = (f.floor() as usize).min(stops.len() - 2);
    stops[i].mix(stops[i + 1], f - i as f32)
}

/// Капсула в пікселях: відрізок по горизонталі (центр, пів довжини) + радіус. Покриття пікселя — від
/// відстані до краю (signed distance), тож заливка, рамка й обрізання точні й дешеві.
#[derive(Clone, Copy)]
struct CapsulePx {
    cx: f32,
    cy: f32,
    half: f32,
    r: f32,
}

impl CapsulePx {
    /// Капсула `w`×`h` pt з центром у (0, 0) системи `ts`.
    fn new(ts: Transform, w: f32, h: f32) -> CapsulePx {
        let r = w.min(h) / 2.0;
        CapsulePx {
            cx: ts.tx,
            cy: ts.ty,
            half: (w / 2.0 - r) * ts.sx,
            r: r * ts.sx,
        }
    }

    /// Відстань від центру пікселя (x, y) до краю, px; усередині — від'ємна.
    #[inline]
    fn sdf(&self, x: i32, y: i32) -> f32 {
        let dx = ((x as f32 + 0.5 - self.cx).abs() - self.half).max(0.0);
        let dy = y as f32 + 0.5 - self.cy;
        (dx * dx + dy * dy).sqrt() - self.r
    }

    /// Пікселі, які зачіпає капсула (з полем `pad`), у межах полотна.
    fn bounds(&self, pad: f32, pw: i32, ph: i32) -> (i32, i32, i32, i32) {
        let e = self.half + self.r + pad;
        (
            ((self.cx - e).floor() as i32).max(0),
            ((self.cy - self.r - pad).floor() as i32).max(0),
            ((self.cx + e).ceil() as i32).min(pw),
            ((self.cy + self.r + pad).ceil() as i32).min(ph),
        )
    }
}

/// Сигма гауса для `.blur(radius:)` SwiftUI: підібрано за сяйвом у PNG з Mac — трохи менша за радіус.
fn blur_sigma(radius: f32) -> f32 {
    radius * 0.92
}

/// Покриття смуги між відстанями `a` і `b` від краю (px) для пікселя на відстані `d`.
#[inline]
fn band(d: f32, a: f32, b: f32) -> f32 {
    (b - d + 0.5).clamp(0.0, 1.0) - (a - d + 0.5).clamp(0.0, 1.0)
}

/// Маска капсули (0…255) лише в її прямокутнику; поза ним — 0.
#[derive(Default)]
struct Clip {
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    data: Vec<u8>,
}

impl Clip {
    #[inline]
    fn get(&self, x: i32, y: i32) -> u8 {
        let (dx, dy) = (x - self.x0, y - self.y0);
        if dx < 0 || dy < 0 || dx >= self.w || dy >= self.h {
            0
        } else {
            self.data[(dy * self.w + dx) as usize]
        }
    }

    fn bounds(&self) -> (i32, i32, i32, i32) {
        (self.x0, self.y0, self.x0 + self.w, self.y0 + self.h)
    }
}

impl Painter<'_> {
    fn paint(&mut self) {
        let (m, t) = (self.m, self.t);
        let w = m.width(t);
        let h = CAPSULE_H;
        let x0 = -w / 2.0;
        let cap = CapsulePx::new(self.base, w, h);

        // маска капсули — для обрізання сяйва, відблиску й спектра
        self.make_clip(&cap);
        // тінь і сама капсула (графіт → пульт зліва направо)
        self.shadow(w);
        self.fill_capsule(x0, w);
        self.back_glow(x0, w);
        // відблиск угорі, рамка і (поки розпізнаємо) світло, що біжить по краю
        self.edges(&cap, x0, w);

        let kk = clamp01((t - m.state_at()) / 0.22) as f32;
        let cts = self.base.pre_translate(0.0, (1.0 - kk) * 3.0);
        self.content(cts, kk, x0, w);
    }

    fn make_clip(&mut self, cap: &CapsulePx) {
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let (xa, ya, xb, yb) = cap.bounds(1.0, pw, ph);
        let clip = &mut self.r.clip;
        clip.x0 = xa;
        clip.y0 = ya;
        clip.w = (xb - xa).max(0);
        clip.h = (yb - ya).max(0);
        clip.data.clear();
        clip.data.resize((clip.w * clip.h) as usize, 0);
        for y in ya..yb {
            let row =
                &mut clip.data[((y - ya) * clip.w) as usize..((y - ya + 1) * clip.w) as usize];
            let dy = y as f32 + 0.5 - cap.cy;
            if dy.abs() < cap.r - 1.0 {
                // рядок далеко від верху й низу: над прямою частиною капсула суцільна, рахуємо лише кінці
                let inner0 = ((cap.cx - cap.half).ceil() as i32).clamp(xa, xb);
                let inner1 = ((cap.cx + cap.half).floor() as i32).clamp(inner0, xb);
                row[(inner0 - xa) as usize..(inner1 - xa) as usize].fill(255);
                for x in (xa..inner0).chain(inner1..xb) {
                    row[(x - xa) as usize] =
                        ((0.5 - cap.sdf(x, y)).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                }
            } else {
                for (i, x) in (xa..xb).enumerate() {
                    row[i] = ((0.5 - cap.sdf(x, y)).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                }
            }
        }
    }

    /// Заливка капсули: спершу графіт (як тінь-підкладка в Swift), зверху градієнт графіт → пульт.
    fn fill_capsule(&mut self, x0: f32, w: f32) {
        let ts = self.base;
        let pw = self.pm.width() as i32;
        let clip = &self.r.clip;
        let (xa, ya, xb, yb) = clip.bounds();
        let (s, d) = (colors::SMOKE, colors::DECK);
        let smoke = rgb8(s);
        let cols: Vec<[u8; 3]> = (xa..xb)
            .map(|x| {
                rgb8(s.mix(
                    d,
                    (((x as f32 + 0.5 - ts.tx) / ts.sx - x0) / w).clamp(0.0, 1.0),
                ))
            })
            .collect();
        let data = self.pm.data_mut();
        for y in ya..yb {
            let crow = &clip.data[((y - ya) * clip.w) as usize..((y - ya + 1) * clip.w) as usize];
            let drow = &mut data[((y * pw + xa) * 4) as usize..((y * pw + xb) * 4) as usize];
            for ((px, &c), col) in drow.as_chunks_mut::<4>().0.iter_mut().zip(crow).zip(&cols) {
                match c {
                    0 => {}
                    255 => {
                        px[..3].copy_from_slice(col);
                        px[3] = 255;
                    }
                    c => {
                        blend8(px, smoke, c as u32);
                        blend8(px, *col, c as u32);
                    }
                }
            }
        }
    }

    fn edges(&mut self, cap: &CapsulePx, x0: f32, w: f32) {
        let (ts, t) = (self.base, self.t);
        let k = ts.sx;
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let (xa, ya, xb, yb) = cap.bounds(2.0, pw, ph);
        let y0 = -CAPSULE_H / 2.0;
        // світло по краю: центр плями, pt
        let sweep = matches!(self.m.state(), BarState::Transcribing).then(|| {
            let u = (t * 0.75).rem_euclid(1.0) as f32;
            x0 - 60.0 + u * (w + 120.0)
        });
        let paper = rgb8(colors::PAPER);
        let fil = rgb8(colors::FILAMENT);
        let clip = &self.r.clip;
        let data = self.pm.data_mut();
        // смуги рамки й світла сягають 1,3 pt углиб і 0,3 pt назовні
        let reach = 1.3 * k + 1.5;
        for y in ya..yb {
            let ly = (y as f32 + 0.5 - ts.ty) / ts.sy;
            // відблиск: прямокутник верхньої половини, paper 0.08 → 0 до середини
            let hl = if (y0..0.0).contains(&ly) {
                (0.08 * (ly / y0) * 255.0 + 0.5) as u32
            } else {
                0
            };
            let dy = y as f32 + 0.5 - cap.cy;
            // рядки посередині: над прямою частиною до краю далеко, рамка — лише на заокруглених кінцях
            let (ia, ib) = if dy.abs() < cap.r - reach {
                (
                    ((cap.cx - cap.half).ceil() as i32).clamp(xa, xb),
                    ((cap.cx + cap.half).floor() as i32).clamp(xa, xb),
                )
            } else {
                (xb, xb)
            };
            let row = (y * pw) as usize;
            if hl > 0 {
                for x in xa..xb {
                    let c = clip.get(x, y) as u32;
                    if c > 0 {
                        let i = (row + x as usize) * 4;
                        blend8(&mut data[i..i + 4], paper, div255(hl * c));
                    }
                }
            }
            for x in (xa..ia.max(xa)).chain(ib.min(xb).max(ia)..xb) {
                let d = cap.sdf(x, y);
                if d > reach || d < -reach {
                    continue;
                }
                let i = (row + x as usize) * 4;
                let px = &mut data[i..i + 4];
                // рамка: штрих 1 pt, утоплений на 0,5 pt — смуга від краю до 1 pt углиб
                let b = band(d, -k, 0.0);
                if b > 0.0 {
                    blend8(px, paper, (0.11 * b * 255.0 + 0.5) as u32);
                }
                if let Some(scx) = sweep {
                    // той самий контур, штрих 1,6 pt: смуга −1,3…0,3 pt; пляма ±55 pt
                    let b = band(d, -1.3 * k, 0.3 * k);
                    let lx = (x as f32 + 0.5 - ts.tx) / ts.sx;
                    let a = 0.95 * (1.0 - (lx - scx).abs() / 55.0).max(0.0);
                    if b > 0.0 && a > 0.0 {
                        blend8(px, fil, (a * b * 255.0 + 0.5) as u32);
                    }
                }
            }
        }
    }

    /// Тінь `.shadow(color: .black.opacity(0.45), radius: 14, x: 0, y: 7)`. SwiftUI малює її не як розмиту
    /// капсулу, а майже як розмитий прямокутник (на кінцях тінь густіша); параметри підібрано за PNG з Mac:
    /// прямокутник ширший за капсулу на 2,5 pt з кожного боку, по висоті −13…26 pt, сигма 12,25 × 14 pt,
    /// непрозорість 0,47. Рахується одразу (добуток двох erf), без розмиття.
    fn shadow(&mut self, w: f32) {
        let ts = self.base;
        let (hw, top, bot, sx, sy, op) =
            (w / 2.0 + 2.5, -13.0f32, 26.0f32, 12.25f32, 14.0f32, 0.47f32);
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let xa = (((-hw - 3.0 * sx) * ts.sx + ts.tx).floor() as i32).max(0);
        let xb = (((hw + 3.0 * sx) * ts.sx + ts.tx).ceil() as i32).min(pw);
        let ya = (((top - 3.0 * sy) * ts.sy + ts.ty).floor() as i32).max(0);
        let yb = (((bot + 3.0 * sy) * ts.sy + ts.ty).ceil() as i32).min(ph);
        if xa >= xb || ya >= yb {
            return;
        }
        let fx: Vec<f32> = (xa..xb)
            .map(|x| {
                let lx = (x as f32 + 0.5 - ts.tx) / ts.sx;
                phi((hw - lx) / sx) - phi((-hw - lx) / sx)
            })
            .collect();
        let clip = &self.r.clip;
        let data = self.pm.data_mut();
        for y in ya..yb {
            let ly = (y as f32 + 0.5 - ts.ty) / ts.sy;
            let fy = op * (phi((bot - ly) / sy) - phi((top - ly) / sy)) * 255.0;
            if fy < 0.5 {
                continue;
            }
            let drow = &mut data[((y * pw + xa) * 4) as usize..((y * pw + xb) * 4) as usize];
            for ((px, &f), x) in drow.as_chunks_mut::<4>().0.iter_mut().zip(&fx).zip(xa..) {
                let a = (f * fy + 0.5) as u32;
                // під суцільною капсулою тіні не видно
                if a == 0 || clip.get(x, y) == 255 {
                    continue;
                }
                let a = a.min(255);
                let ia = 255 - a;
                for v in &mut px[..3] {
                    *v = div255(*v as u32 * ia) as u8;
                }
                px[3] = (a + div255(px[3] as u32 * ia)) as u8;
            }
        }
    }

    // тепле сяйво всередині капсули — від повільної гучності, тож воно «дихає», а не блимає
    fn back_glow(&mut self, x0: f32, w: f32) {
        let (m, t, base) = (self.m, self.t, self.base);
        let sigma = blur_sigma(13.0) * base.sx;
        let ellipse =
            |x: f32, y: f32, ew: f32, eh: f32| rect(x, y, ew, eh).and_then(PathBuilder::from_oval);
        match m.state() {
            BarState::Recording => {
                let a = 0.12 + 0.5 * m.levels.slow(t);
                let stops = [colors::EMBER, colors::AMBER, colors::FILAMENT];
                if let Some(e) = ellipse(x0 + w * 0.06, CAPSULE_H / 2.0 - 12.0, w * 0.88, 26.0) {
                    self.blurred_fill(
                        &e,
                        base,
                        sigma,
                        Fill::HGradient(&stops, x0, x0 + w),
                        a,
                        true,
                    );
                }
            }
            BarState::Transcribing => {
                let cx = (t * 2.2).sin() as f32 * w * 0.33;
                if let Some(e) = ellipse(cx - 40.0, -18.0, 80.0, 36.0) {
                    self.blurred_fill(&e, base, sigma, Fill::Solid(colors::AMBER), 0.42, true);
                }
            }
            BarState::Done(_) => {
                let a = 0.22 + 0.5 * (-(t - m.state_at()) / 0.5).exp() as f32;
                if let Some(e) = ellipse(x0 - 10.0, -22.0, 90.0, 44.0) {
                    self.blurred_fill(&e, base, sigma, Fill::Solid(colors::AMBER), a, true);
                }
            }
            BarState::Message { tint, .. } => {
                let c = match tint {
                    crate::BarTint::Warning => colors::SIGNAL,
                    crate::BarTint::Success => colors::AMBER,
                    _ => return,
                };
                if let Some(e) = ellipse(x0 - 10.0, -22.0, 90.0, 44.0) {
                    self.blurred_fill(&e, base, sigma, Fill::Solid(c), 0.4, true);
                }
            }
        }
    }

    /// Розмита заливка контуру: маска → розмиття (гаус із сигмою `sigma` px) → колір.
    /// `clip` — обрізати капсулою.
    fn blurred_fill(
        &mut self,
        path: &Path,
        ts: Transform,
        sigma: f32,
        fill: Fill,
        opacity: f32,
        clip: bool,
    ) {
        if opacity <= 0.0 {
            return;
        }
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let (bx0, by0, bx1, by1) = map_rect(ts, path.bounds());
        let margin = (3.0 * sigma).ceil() + 1.0;
        // що буде видно: полотно (або капсула, якщо обрізаємо)
        let (mut vx0, mut vy0, mut vx1, mut vy1) = (0, 0, pw, ph);
        if clip {
            let (cx0, cy0, cx1, cy1) = self.r.clip.bounds();
            vx0 = vx0.max(cx0);
            vy0 = vy0.max(cy0);
            vx1 = vx1.min(cx1);
            vy1 = vy1.min(cy1);
        }
        let ox0 = vx0.max((bx0 - margin).floor() as i32);
        let oy0 = vy0.max((by0 - margin).floor() as i32);
        let ox1 = vx1.min((bx1 + margin).ceil() as i32);
        let oy1 = vy1.min((by1 + margin).ceil() as i32);
        if ox0 >= ox1 || oy0 >= oy1 {
            return;
        }
        // область маски: видиме + поле розмиття, але не далі за сам контур + поле
        let f = (sigma / 2.5).floor().clamp(1.0, 4.0);
        let fi = f as i32;
        let m = margin as i32;
        let dx0 = ((ox0 - m).max((bx0 - margin).floor() as i32)).div_euclid(fi) * fi;
        let dy0 = ((oy0 - m).max((by0 - margin).floor() as i32)).div_euclid(fi) * fi;
        let dx1 = (ox1 + m).min((bx1 + margin).ceil() as i32);
        let dy1 = (oy1 + m).min((by1 + margin).ceil() as i32);
        let lw = ((dx1 - dx0) as f32 / f).ceil() as u32 + 1;
        let lh = ((dy1 - dy0) as f32 / f).ceil() as u32 + 1;
        let Some(mut mask) = Mask::new(lw, lh) else {
            return;
        };
        let mts = ts
            .post_translate(-dx0 as f32, -dy0 as f32)
            .post_scale(1.0 / f, 1.0 / f);
        mask.fill_path(path, FillRule::Winding, true, mts);
        let (lw, lh) = (lw as usize, lh as usize);
        self.r.mask.clear();
        self.r.mask.extend_from_slice(mask.data());
        blur_mask(&mut self.r.mask, lw, lh, sigma / f, &mut self.r.tmp);

        // колір для кожного стовпчика
        let cols: Vec<[u8; 3]> = (ox0..ox1)
            .map(|x| match fill {
                Fill::Solid(c) => rgb8(c),
                Fill::HGradient(stops, gx0, gx1) => {
                    let lx = (x as f32 + 0.5 - ts.tx) / ts.sx;
                    rgb8(grad_color(stops, (lx - gx0) / (gx1 - gx0)))
                }
            })
            .collect();
        // вибірка з маски (білінійна, якщо зменшена): індекси й вага 0…256
        let sample_idx = |p: i32, d0: i32, n: usize| -> (usize, usize, u32) {
            let u = (((p - d0) as f32 + 0.5) / f - 0.5).max(0.0);
            let i = (u.floor() as usize).min(n - 1);
            let j = (i + 1).min(n - 1);
            (i, j, ((u - i as f32) * 256.0) as u32)
        };
        let xs: Vec<(usize, usize, u32)> = (ox0..ox1).map(|x| sample_idx(x, dx0, lw)).collect();
        let clip_data = clip.then_some(&self.r.clip);
        let data = self.pm.data_mut();
        let lm = &self.r.mask;
        // прозорість 0…256
        let op = (opacity.clamp(0.0, 1.0) * 256.0) as u32;
        for y in oy0..oy1 {
            let (j0, j1, wy) = sample_idx(y, dy0, lh);
            let r0 = &lm[j0 * lw..(j0 + 1) * lw];
            let r1 = &lm[j1 * lw..(j1 + 1) * lw];
            let drow = &mut data[((y * pw + ox0) * 4) as usize..((y * pw + ox1) * 4) as usize];
            for (((px, &(i0, i1, wx)), col), x) in drow
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(&xs)
                .zip(&cols)
                .zip(ox0..)
            {
                // 0…255·256·256
                let top = r0[i0] as u32 * (256 - wx) + r0[i1] as u32 * wx;
                let bot = r1[i0] as u32 * (256 - wx) + r1[i1] as u32 * wx;
                let m = (top * (256 - wy) + bot * wy) >> 16;
                if m == 0 {
                    continue;
                }
                let mut a = (m * op) >> 8;
                if let Some(cd) = clip_data {
                    let c = cd.get(x, y) as u32;
                    if c == 0 {
                        continue;
                    }
                    a = div255(a * c);
                }
                blend8(px, *col, a);
            }
        }
    }

    fn content(&mut self, c: Transform, k: f32, x0: f32, w: f32) {
        if k <= 0.0 {
            return;
        }
        let (m, t) = (self.m, self.t);
        let x1 = x0 + w;
        match m.state() {
            BarState::Recording => {
                match m.style {
                    BarStyle::Spectrum => self.spectrum_tape(c, k, x0, x1 - 52.0),
                    BarStyle::Tape => self.tape(c, k, x0 + 18.0, x1 - 52.0),
                    BarStyle::Wave => self.wave(c, k, x0 + 20.0, x1 - 54.0),
                }
                let s = clock(t - m.rec_start);
                self.text(
                    &s,
                    Weight::Semibold,
                    TIMER_SIZE,
                    true,
                    c,
                    (x1 - 16.0, 0.0),
                    Anchor::Trailing,
                    colors::ASH,
                    k,
                );
            }
            BarState::Transcribing => {
                self.loader(c, k, x0 + 19.0);
                let dots = ".".repeat(((t * 2.6) as i64).rem_euclid(4) as usize);
                let s = format!("{}{dots}", m.transcribing_title);
                self.text(
                    &s,
                    Weight::Semibold,
                    TEXT_SIZE,
                    false,
                    c,
                    (x0 + 52.0, 0.0),
                    Anchor::Leading,
                    colors::PAPER,
                    k,
                );
            }
            BarState::Done(detail) => {
                self.check(c, k, (x0 + 25.0, 0.0));
                let d = (!detail.is_empty()).then_some(detail.as_str());
                self.title_detail(c, k, &m.done_title, d, x0 + 44.0);
            }
            BarState::Message {
                icon,
                tint,
                title,
                detail,
            } => {
                draw_icon(self.pm, icon, c, (x0 + 24.0, 0.0), tint.color(), k);
                self.title_detail(c, k, title, detail.as_deref(), x0 + 42.0);
            }
        }
    }

    fn title_detail(&mut self, c: Transform, k: f32, title: &str, detail: Option<&str>, x: f32) {
        let w = self.text(
            title,
            Weight::Semibold,
            TEXT_SIZE,
            false,
            c,
            (x, 0.0),
            Anchor::Leading,
            colors::PAPER,
            k,
        );
        if let Some(d) = detail {
            let s = format!("· {d}");
            self.text(
                &s,
                Weight::Regular,
                TEXT_SIZE,
                false,
                c,
                (x + w + 5.0, 0.0),
                Anchor::Leading,
                colors::ASH,
                k,
            );
        }
    }

    /// Рядок тексту; по вертикалі — по центру рядка (як `anchor: .leading` у SwiftUI). Повертає ширину, pt.
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        s: &str,
        weight: Weight,
        size: f32,
        tabular: bool,
        ts: Transform,
        pos: (f32, f32),
        anchor: Anchor,
        color: Rgb,
        alpha: f32,
    ) -> f32 {
        let fonts = self.fonts;
        let mut layout = std::mem::take(&mut self.r.layout);
        let width = fonts.layout(s, weight, tabular, &mut layout) * size;
        if !fonts.has_text() || alpha <= 0.0 {
            self.r.layout = layout;
            return width;
        }
        let x = match anchor {
            Anchor::Leading => pos.0,
            Anchor::Trailing => pos.0 - width,
        };
        // базова лінія: великі літери трохи нижче центру, як у SF (рядок центрується за ascent/descent)
        let baseline = pos.1 + size * (fonts.cap_height(weight) / 2.0 + 0.025);
        let size_px = (size * ts.sx * 64.0).round() / 64.0;
        let ox = ts.sx * x + ts.tx;
        let by = ts.sy * baseline + ts.ty;
        // позиція з точністю до чверті пікселя (і в кеші гліфів — так само)
        let quarter = |v: f32| {
            let q = (v * 4.0).round();
            ((q / 4.0).floor(), (q.rem_euclid(4.0)) as u8)
        };
        for g in &layout {
            let (ix, sx) = quarter(ox + g.x_em * size_px);
            let (iy, sy) = quarter(by + g.y_em * size_px);
            let key = GlyphKey {
                face: g.face,
                id: g.id.0,
                size: (size_px * 64.0) as u32,
                sub: (sx, sy),
            };
            let bm = self
                .r
                .glyphs
                .entry(key)
                .or_insert_with(|| rasterize(fonts, g, size_px, sx, sy));
            if let Some(bm) = bm {
                blend_coverage(
                    self.pm,
                    &bm.cov,
                    bm.w,
                    bm.h,
                    1,
                    ix as i32 + bm.left,
                    iy as i32 + bm.top,
                    color,
                    alpha,
                );
            }
        }
        self.r.layout = layout;
        width
    }

    // «Спектр»: стрічка спектра голосу, як у звуковому редакторі (угорі високі частоти, яскравіше — гучніше).
    // Праворуч світиться «головка запису», де звук входить у стрічку; ліворуч стрічка м'яко гасне.
    fn spectrum_tape(&mut self, c: Transform, k: f32, x0: f32, x1: f32) {
        let (m, t) = (self.m, self.t);
        let tape = &m.spectrum;
        let h = CAPSULE_H - 10.0;
        let col_w = 1.8;
        let width = SpectrumTape::COLUMNS as f32 * col_w;
        if tape.has_image() {
            // новий стовпчик в'їжджає плавно, а не стрибком
            let lag = if tape.last_t() > 0.0 {
                clamp01((t - tape.last_t()) / tape.period()) as f32
            } else {
                1.0
            };
            let right = x1 + col_w - lag * col_w;
            self.draw_tape_image(c, k, (right - width, -h / 2.0, width, h), x0, x1);
        }
        // головка запису
        let e = m.levels.fast(t);
        if let Some(r) = rect(x1 - 1.5, -h / 2.0 + 2.0, 3.0, h - 4.0) {
            let p = rrect(r.x(), r.y(), r.width(), r.height(), 1.5);
            self.blurred_fill(
                &p,
                c,
                blur_sigma(3.0) * c.sx,
                Fill::Solid(colors::AMBER),
                (0.3 + 0.55 * e) * k,
                false,
            );
        }
        let p = rrect(x1 - 0.75, -h / 2.0 + 4.0, 1.5, h - 8.0, 0.75);
        self.pm.fill_path(
            &p,
            &solid(colors::FILAMENT, (0.5 + 0.5 * e) * k),
            FillRule::Winding,
            c,
            None,
        );
    }

    /// Картинка стрічки (120×28) у прямокутник `dst` (pt), з білінійним згладжуванням; ліворуч від x0+8…x0+64
    /// гасне, праворуч від x1 стерта; обрізана капсулою.
    fn draw_tape_image(
        &mut self,
        c: Transform,
        k: f32,
        dst: (f32, f32, f32, f32),
        x0: f32,
        x1: f32,
    ) {
        let (rx, ry, rw, rh) = dst;
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let px = |x: f32| x * c.sx + c.tx;
        let py = |y: f32| y * c.sy + c.ty;
        let (left, right) = (px(rx.max(x0)), px((rx + rw).min(x1)));
        let (top, bottom) = (py(ry), py(ry + rh));
        let xa = (left.floor() as i32).max(0);
        let xb = (right.ceil() as i32).min(pw);
        let ya = (top.floor() as i32).max(0);
        let yb = (bottom.ceil() as i32).min(ph);
        if xa >= xb || ya >= yb {
            return;
        }
        let img = self.m.spectrum.pixels();
        let (iw, ih) = (SpectrumTape::COLUMNS, SpectrumTape::ROWS);
        let clip = &self.r.clip;
        let data = self.pm.data_mut();
        // по стовпчиках: координата в картинці й скільки лишається після стирання
        let cols: Vec<(usize, usize, f32, f32)> = (xa..xb)
            .map(|x| {
                let lx = (x as f32 + 0.5 - c.tx) / c.sx;
                let u = ((lx - rx) / rw * iw as f32 - 0.5).clamp(0.0, (iw - 1) as f32);
                let i = (u.floor() as usize).min(iw - 1);
                let j = (i + 1).min(iw - 1);
                // ліве згасання: чорне на x0+8 → прозоре на x0+64 (destinationOut)
                let fade = if lx < x0 + 64.0 {
                    clamp01(((lx - (x0 + 8.0)) / 56.0) as f64) as f32
                } else {
                    1.0
                };
                // покриття пікселя по x: обрізання праворуч (x1) і краї картинки
                let cov = ((x as f32 + 1.0).min(right) - (x as f32).max(left)).clamp(0.0, 1.0);
                (i, j, u - i as f32, fade * cov)
            })
            .collect();
        for y in ya..yb {
            let ly = (y as f32 + 0.5 - c.ty) / c.sy;
            let v = ((ly - ry) / rh * ih as f32 - 0.5).clamp(0.0, (ih - 1) as f32);
            let r0 = (v.floor() as usize).min(ih - 1);
            let r1 = (r0 + 1).min(ih - 1);
            let wy = v - r0 as f32;
            let covy = ((y as f32 + 1.0).min(bottom) - (y as f32).max(top)).clamp(0.0, 1.0);
            let prow = (y * pw) as usize;
            for (ci, x) in (xa..xb).enumerate() {
                let (i, j, wx, keep) = cols[ci];
                let mut a = keep * covy * k;
                let pi = prow + x as usize;
                a *= clip.get(x, y) as f32 / 255.0;
                if a <= 0.0 {
                    continue;
                }
                let s = |r: usize, col: usize, ch: usize| img[(r * iw + col) * 4 + ch] as f32;
                let mut out = [0.0f32; 4];
                for (ch, o) in out.iter_mut().enumerate() {
                    let top = s(r0, i, ch) + (s(r0, j, ch) - s(r0, i, ch)) * wx;
                    let bot = s(r1, i, ch) + (s(r1, j, ch) - s(r1, i, ch)) * wx;
                    *o = (top + (bot - top) * wy) * a;
                }
                if out[3] < 0.5 {
                    continue;
                }
                let d = &mut data[pi * 4..pi * 4 + 4];
                let ia = 1.0 - out[3] / 255.0;
                for ch in 0..4 {
                    d[ch] = (out[ch] + d[ch] as f32 * ia + 0.5).min(255.0) as u8;
                }
            }
        }
    }

    // «Стрічка»: пагорби голосу (плавна гучність за кожні 70 мс), найсвіжіше праворуч, пливе рівно
    fn tape(&mut self, c: Transform, k: f32, x0: f32, x1: f32) {
        let (m, t) = (self.m, self.t);
        let lv = &m.levels;
        let (step, bw, max_h, min_h) = (5.5f32, 3.0f32, CAPSULE_H - 14.0, 3.0f32);
        let pos = ((t - 0.03 - m.rec_start) / LevelHistory::SLOT).max(0.0);
        let k_now = pos.floor() as i64;
        let frac = (pos - pos.floor()) as f32;
        let n = ((x1 - x0) / step) as i64 + 2;
        for i in 0..n {
            let x = x1 - bw - (i as f32 + frac) * step;
            if x < x0 - bw {
                break;
            }
            let raw = if i == 0 {
                lv.fast(t)
            } else {
                lv.slot_level(k_now - i)
            } as f64;
            let v = clamp01((raw - 0.18) / 0.72); // більше контрасту: тихе — низько, голос — пагорби
            let h = min_h + (max_h - min_h) * v.powf(1.1) as f32;
            let u = (x - x0) / (x1 - x0);
            let a = ((0.34 + 0.66 * u) * clamp01(((x - x0) / 26.0) as f64) as f32).max(0.0) * k;
            if a <= 0.0 {
                continue;
            }
            let col = glow(0.12 + 0.88 * v);
            self.bar(c, x, -h / 2.0, bw, h, col, a * 0.45, a);
        }
    }

    /// Вертикальний стовпчик із заокругленими кінцями (радіус — пів ширини) і прозорістю, що росте від
    /// країв (`a_edge`) до середини (`a_mid`). Те саме, що rrect + лінійний градієнт, але без tiny-skia:
    /// покриття — від відстані до осі стовпчика, тож десятки стовпчиків малюються за мікросекунди.
    #[allow(clippy::too_many_arguments)]
    fn bar(
        &mut self,
        c: Transform,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        col: Rgb,
        a_edge: f32,
        a_mid: f32,
    ) {
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let r = w.min(h) / 2.0 * c.sx;
        let cx = (x + w / 2.0) * c.sx + c.tx;
        let (top, bottom) = (y * c.sy + c.ty, (y + h) * c.sy + c.ty);
        let (s0, s1) = (top + r, bottom - r);
        let xa = ((cx - r - 1.0).floor() as i32).max(0);
        let xb = ((cx + r + 1.0).ceil() as i32).min(pw);
        let ya = ((top - 1.0).floor() as i32).max(0);
        let yb = ((bottom + 1.0).ceil() as i32).min(ph);
        let c8 = rgb8(col);
        let data = self.pm.data_mut();
        for py in ya..yb {
            let fy = py as f32 + 0.5;
            let dy = if fy < s0 {
                s0 - fy
            } else if fy > s1 {
                fy - s1
            } else {
                0.0
            };
            // прозорість за градієнтом: край → середина → край
            let u = ((fy - top) / (bottom - top)).clamp(0.0, 1.0);
            let a = a_edge + (a_mid - a_edge) * (1.0 - (2.0 * u - 1.0).abs());
            let row = (py * pw) as usize;
            for px in xa..xb {
                let dx = px as f32 + 0.5 - cx;
                let cov = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let i = (row + px as usize) * 4;
                blend8(
                    &mut data[i..i + 4],
                    c8,
                    ((cov * a).min(1.0) * 255.0 + 0.5) as u32,
                );
            }
        }
    }

    // «Хвиля»: три лінії, амплітуда від плавної гучності, кінці притиснуті
    fn wave(&mut self, c: Transform, k: f32, x0: f32, x1: f32) {
        let (m, t) = (self.m, self.t);
        let e = 0.5 * m.levels.fast(t) + 0.5 * m.levels.slow(t);
        let amp = (0.12 + 0.88 * e) * CAPSULE_H * 0.3;
        let lines = [
            (colors::EMBER, 0.95f32, 1.6f64, 2.6f64),
            (colors::AMBER, 0.75, 2.3, -2.0),
            (colors::FILAMENT, 0.6, 1.1, 3.4),
        ];
        for (col, a, f, sp) in lines {
            let mut pb = PathBuilder::new();
            let (x0d, x1d) = (x0 as f64, x1 as f64);
            let mut x = x0d;
            while x <= x1d {
                let u = (x - x0d) / (x1d - x0d);
                let y = ((u * std::f64::consts::PI * 2.0 * f + t * sp).sin()
                    * (std::f64::consts::PI * u).sin()) as f32
                    * amp
                    * a;
                if x == x0d {
                    pb.move_to(x as f32, y);
                } else {
                    pb.line_to(x as f32, y);
                }
                x += 1.5;
            }
            let Some(path) = pb.finish() else { continue };
            if let Some(glow_path) = path.stroke(&round_stroke(3.0), c.sx) {
                self.blurred_fill(
                    &glow_path,
                    c,
                    blur_sigma(2.5) * c.sx,
                    Fill::Solid(col),
                    0.5 * k,
                    false,
                );
            }
            self.pm
                .stroke_path(&path, &solid(col, 0.95 * k), &round_stroke(1.7), c, None);
        }
    }

    // розпізнаю: п'ять стовпчиків біжать хвилею
    fn loader(&mut self, c: Transform, k: f32, x0: f32) {
        let t = self.t;
        for i in 0..5 {
            let h = 4.0 + 12.0 * (0.5 + 0.5 * (t * 6.5 - i as f64 * 0.75).sin()) as f32;
            let x = x0 + i as f32 * 5.5;
            let a = 0.95 * k;
            self.bar(c, x, -h / 2.0, 2.8, h, glow(0.2 + 0.2 * i as f64), a, a);
        }
    }

    // галочка малюється сама за 0,32 с
    fn check(&mut self, c: Transform, k: f32, p: (f32, f32)) {
        if let Some(r) = rect(p.0 - 10.0, p.1 - 10.0, 20.0, 20.0).and_then(PathBuilder::from_oval) {
            self.pm.fill_path(
                &r,
                &solid(colors::AMBER, 0.2 * k),
                FillRule::Winding,
                c,
                None,
            );
        }
        let pts = [
            (p.0 - 4.6, p.1 + 0.4),
            (p.0 - 1.3, p.1 + 3.7),
            (p.0 + 4.8, p.1 - 3.5),
        ];
        let q = ease_out((self.t - self.m.state_at()) / 0.32) as f32;
        if let Some(path) = trimmed_polyline(&pts, q) {
            self.pm.stroke_path(
                &path,
                &solid(colors::FILAMENT, k),
                &round_stroke(2.2),
                c,
                None,
            );
        }
    }
}

/// Функція розподілу стандартного гауса (через erf, Абрамовіц–Стіган 7.1.26, похибка < 2e-7).
fn phi(z: f32) -> f32 {
    let x = z as f64 / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let y = 1.0
        - (((((1.061_405_429 * t - 1.453_152_027) * t) + 1.421_413_741) * t - 0.284_496_736) * t
            + 0.254_829_592)
            * t
            * (-x * x).exp();
    let erf = if x >= 0.0 { y } else { -y };
    (0.5 * (1.0 + erf)) as f32
}

/// Перша частка `q` (0…1) довжини ламаної.
fn trimmed_polyline(pts: &[(f32, f32)], q: f32) -> Option<Path> {
    if q <= 0.0 {
        return None;
    }
    let lens: Vec<f32> = pts
        .windows(2)
        .map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt())
        .collect();
    let total: f32 = lens.iter().sum();
    let mut left = total * q.min(1.0);
    let mut pb = PathBuilder::new();
    pb.move_to(pts[0].0, pts[0].1);
    for (i, &l) in lens.iter().enumerate() {
        if left <= 0.0 {
            break;
        }
        let f = (left / l).min(1.0);
        let (a, b) = (pts[i], pts[i + 1]);
        pb.line_to(a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f);
        left -= l;
    }
    pb.finish()
}

/// Наскільки потовщувати гліфи з кожного боку, частка кегля: CoreText на Mac малює світлий текст на темному
/// трохи жирніше за «чистий» контур (≈0,3 px на 13 pt @2x); без цього текст виглядає блідим і тонким.
const TEXT_DILATE_EM: f32 = 0.012;

fn rasterize(
    fonts: &Fonts,
    g: &PlacedGlyph,
    size_px: f32,
    sub_x: u8,
    sub_y: u8,
) -> Option<GlyphBitmap> {
    let face = fonts.face(g.face)?;
    let outline = face.font().outline(g.id)?;
    let s = size_px / face.units_per_em();
    let (ox, oy) = (sub_x as f32 / 4.0, sub_y as f32 / 4.0);
    let dilate = TEXT_DILATE_EM * size_px;
    let pad = dilate + 1.0;
    // bounds: min.y — верх (y угору в шрифті)
    let left = (outline.bounds.min.x * s + ox - pad).floor();
    let top = (-outline.bounds.min.y * s + oy - pad).floor();
    let right = (outline.bounds.max.x * s + ox + pad).ceil();
    let bottom = (-outline.bounds.max.y * s + oy + pad).ceil();
    let (w, h) = ((right - left) as u32, (bottom - top) as u32);
    let mut mask = Mask::new(w, h)?;
    let tx = |p: ab_glyph::Point| (p.x * s + ox - left, -p.y * s + oy - top);
    let mut pb = PathBuilder::new();
    let mut cur: Option<ab_glyph::Point> = None;
    for c in &outline.curves {
        let (p0, end) = match *c {
            OutlineCurve::Line(a, b) => (a, b),
            OutlineCurve::Quad(a, _, b) => (a, b),
            OutlineCurve::Cubic(a, _, _, b) => (a, b),
        };
        if cur != Some(p0) {
            if cur.is_some() {
                pb.close();
            }
            let (x, y) = tx(p0);
            pb.move_to(x, y);
        }
        match *c {
            OutlineCurve::Line(_, b) => {
                let (x, y) = tx(b);
                pb.line_to(x, y);
            }
            OutlineCurve::Quad(_, c1, b) => {
                let ((x1, y1), (x, y)) = (tx(c1), tx(b));
                pb.quad_to(x1, y1, x, y);
            }
            OutlineCurve::Cubic(_, c1, c2, b) => {
                let ((x1, y1), (x2, y2), (x, y)) = (tx(c1), tx(c2), tx(b));
                pb.cubic_to(x1, y1, x2, y2, x, y);
            }
        }
        cur = Some(end);
    }
    pb.close();
    let path = pb.finish()?;
    mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
    if dilate > 0.01 {
        let st = Stroke {
            width: 2.0 * dilate,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        if let Some(band) = path.stroke(&st, 1.0) {
            mask.fill_path(&band, FillRule::Winding, true, Transform::identity());
        }
    }
    Some(GlyphBitmap {
        left: left as i32,
        top: top as i32,
        w: w as usize,
        h: h as usize,
        cov: mask.data().to_vec(),
    })
}

/// «0:03» — хвилини й секунди від початку запису.
pub fn clock(seconds: f64) -> String {
    let s = if seconds > 0.0 { seconds as i64 } else { 0 };
    format!("{}:{:02}", s / 60, s % 60)
}
