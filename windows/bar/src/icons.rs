//! Значки повідомлень — прості векторні контури, схожі на SF Symbols (13 pt, bold), щоб на кожній системі
//! смужка виглядала однаково. Назви — як у SF Symbols. Координати в pt, (0, 0) — точка, куди на Mac ставився
//! центр символу; y — униз.
use crate::palette::Rgb;
use tiny_skia::{
    BlendMode, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, Transform,
};

/// Усі значки, які вміє смужка.
pub const NAMES: [&str; 10] = [
    "checkmark",
    "xmark",
    "exclamationmark.triangle.fill",
    "mic.slash.fill",
    "ear",
    "doc.on.clipboard",
    "tray",
    "key.fill",
    "wifi.slash",
    "arrow.clockwise",
];

/// Чи є такий значок.
pub fn exists(name: &str) -> bool {
    NAMES.contains(&name)
}

enum Op {
    Fill(Path),
    Stroke(Path, f32),
    /// витерти (просвіт до тла)
    Clear(Path),
    ClearStroke(Path, f32),
}

fn polyline(pts: &[(f32, f32)]) -> Path {
    let mut pb = PathBuilder::new();
    pb.move_to(pts[0].0, pts[0].1);
    for p in &pts[1..] {
        pb.line_to(p.0, p.1);
    }
    pb.finish().expect("polyline")
}

fn circle(cx: f32, cy: f32, r: f32) -> Path {
    PathBuilder::from_circle(cx, cy, r).expect("circle")
}

/// Многокутник із заокругленими кутами (радіус для кожної вершини окремо).
pub(crate) fn rounded_polygon(pts: &[(f32, f32)], radii: &[f32]) -> Path {
    let n = pts.len();
    let mut pb = PathBuilder::new();
    for i in 0..n {
        let v = pts[i];
        let p = pts[(i + n - 1) % n];
        let q = pts[(i + 1) % n];
        let r = radii[i.min(radii.len() - 1)];
        let (d1x, d1y, l1) = unit(p.0 - v.0, p.1 - v.1);
        let (d2x, d2y, l2) = unit(q.0 - v.0, q.1 - v.1);
        let cos = (d1x * d2x + d1y * d2y).clamp(-1.0, 1.0);
        let theta = cos.acos(); // кут при вершині
        let tan_half = (theta / 2.0).tan();
        let mut t = if tan_half > 1e-4 { r / tan_half } else { 0.0 };
        t = t.min(l1 / 2.0).min(l2 / 2.0);
        let r_eff = t * tan_half;
        let a = (v.0 + d1x * t, v.1 + d1y * t);
        let b = (v.0 + d2x * t, v.1 + d2y * t);
        if i == 0 {
            pb.move_to(a.0, a.1);
        } else {
            pb.line_to(a.0, a.1);
        }
        if t > 0.0 {
            let sweep = std::f32::consts::PI - theta;
            let h = 4.0 / 3.0 * (sweep / 4.0).tan() * r_eff;
            pb.cubic_to(
                a.0 - d1x * h,
                a.1 - d1y * h,
                b.0 - d2x * h,
                b.1 - d2y * h,
                b.0,
                b.1,
            );
        }
    }
    pb.close();
    pb.finish().expect("rounded polygon")
}

fn unit(x: f32, y: f32) -> (f32, f32, f32) {
    let l = (x * x + y * y).sqrt().max(1e-6);
    (x / l, y / l, l)
}

/// Заокруглений прямокутник.
pub(crate) fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let k = 0.552_284_8 * r;
    let (x1, y1) = (x + w, y + h);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x1 - r, y);
    pb.cubic_to(x1 - r + k, y, x1, y + r - k, x1, y + r);
    pb.line_to(x1, y1 - r);
    pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
    pb.line_to(x + r, y1);
    pb.cubic_to(x + r - k, y1, x, y1 - r + k, x, y1 - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
        .unwrap_or_else(|| PathBuilder::from_circle(x, y, 0.01).expect("dot"))
}

/// Дуга кола (кути в радіанах, y униз — кут росте за годинниковою стрілкою).
fn arc(pb: &mut PathBuilder, cx: f32, cy: f32, r: f32, a0: f32, a1: f32, start: bool) {
    let segs = ((a1 - a0).abs() / (std::f32::consts::FRAC_PI_2))
        .ceil()
        .max(1.0) as usize;
    let step = (a1 - a0) / segs as f32;
    let h = 4.0 / 3.0 * (step / 4.0).tan() * r;
    let pt = |a: f32| (cx + r * a.cos(), cy + r * a.sin());
    let p0 = pt(a0);
    if start {
        pb.move_to(p0.0, p0.1);
    } else {
        pb.line_to(p0.0, p0.1);
    }
    for i in 0..segs {
        let s = a0 + step * i as f32;
        let e = s + step;
        let (ps, pe) = (pt(s), pt(e));
        pb.cubic_to(
            ps.0 - h * s.sin(),
            ps.1 + h * s.cos(),
            pe.0 + h * e.sin(),
            pe.1 - h * e.cos(),
            pe.0,
            pe.1,
        );
    }
}

fn deg(d: f32) -> f32 {
    d.to_radians()
}

fn ops(name: &str) -> Option<Vec<Op>> {
    let v = match name {
        "checkmark" => vec![Op::Stroke(
            polyline(&[(-4.8, 0.5), (-1.5, 4.3), (5.0, -4.8)]),
            2.1,
        )],
        "xmark" => vec![
            Op::Stroke(polyline(&[(-4.55, -4.35), (4.05, 4.25)]), 2.1),
            Op::Stroke(polyline(&[(4.05, -4.35), (-4.55, 4.25)]), 2.1),
        ],
        "exclamationmark.triangle.fill" => {
            let tri = rounded_polygon(&[(-0.3, -7.6), (7.67, 6.15), (-8.27, 6.15)], &[1.6]);
            vec![
                Op::Fill(tri),
                Op::Clear(rrect(-1.05, -2.55, 1.5, 4.35, 0.75)),
                Op::Clear(circle(-0.3, 3.3, 0.9)),
            ]
        }
        "doc.on.clipboard" => {
            let doc = rounded_polygon(
                &[
                    (-6.35, -3.95),
                    (-1.9, -3.95),
                    (2.15, 0.1),
                    (2.15, 6.55),
                    (-6.35, 6.55),
                ],
                &[1.9, 0.4, 0.4, 1.9, 1.9],
            );
            let fold = rounded_polygon(&[(-1.7, -3.6), (-1.7, 0.5), (2.2, 0.5)], &[0.3, 0.9, 0.3]);
            vec![
                Op::Fill(rrect(-4.2, -8.5, 11.0, 13.2, 2.3)),
                Op::Clear(rrect(-0.55, -6.85, 3.9, 1.15, 0.57)),
                Op::Clear(doc.clone()),
                Op::ClearStroke(doc.clone(), 3.5),
                Op::Stroke(doc, 1.5),
                Op::Fill(fold),
            ]
        }
        "mic.slash.fill" => {
            let mut stand = PathBuilder::new();
            stand.move_to(-4.7, -1.4);
            stand.cubic_to(-4.7, 4.2, 4.7, 4.2, 4.7, -1.4);
            let stand = stand.finish()?;
            let slash = polyline(&[(-5.6, -6.6), (5.6, 6.4)]);
            vec![
                Op::Fill(rrect(-2.6, -7.2, 5.2, 9.0, 2.6)),
                Op::Stroke(stand, 1.5),
                Op::Stroke(polyline(&[(0.0, 2.8), (0.0, 5.6)]), 1.5),
                Op::Stroke(polyline(&[(-2.7, 6.2), (2.7, 6.2)]), 1.5),
                Op::ClearStroke(slash.clone(), 4.2),
                Op::Stroke(slash, 1.6),
            ]
        }
        "ear" => {
            let mut outer = PathBuilder::new();
            outer.move_to(-4.4, -0.9);
            outer.cubic_to(-4.4, -5.6, 4.6, -6.0, 4.6, -0.9);
            outer.cubic_to(4.6, 1.8, 2.3, 2.5, 1.9, 4.6);
            outer.cubic_to(1.5, 6.6, -1.3, 7.5, -2.7, 5.5);
            let outer = outer.finish()?;
            let mut inner = PathBuilder::new();
            inner.move_to(-1.5, -0.3);
            inner.cubic_to(-1.5, -2.7, 1.9, -2.7, 1.9, -0.5);
            inner.cubic_to(1.9, 0.8, 0.7, 1.1, 0.3, 2.0);
            let inner = inner.finish()?;
            vec![Op::Stroke(outer, 1.6), Op::Stroke(inner, 1.4)]
        }
        "tray" => {
            let outer = rounded_polygon(
                &[
                    (-4.7, -5.4),
                    (4.7, -5.4),
                    (6.8, 0.2),
                    (6.8, 5.0),
                    (-6.8, 5.0),
                    (-6.8, 0.2),
                ],
                &[1.0, 1.0, 0.6, 1.7, 1.7, 0.6],
            );
            let mut inner = PathBuilder::new();
            inner.move_to(-6.6, 0.4);
            inner.line_to(-2.7, 0.4);
            inner.cubic_to(-2.7, 2.3, 2.7, 2.3, 2.7, 0.4);
            inner.line_to(6.6, 0.4);
            let inner = inner.finish()?;
            vec![Op::Stroke(outer, 1.5), Op::Stroke(inner, 1.5)]
        }
        "key.fill" => vec![
            Op::Fill(circle(0.0, -3.4, 3.9)),
            Op::Fill(rrect(-1.25, -1.0, 2.5, 8.0, 1.25)),
            Op::Fill(rrect(0.5, 2.4, 2.6, 1.4, 0.5)),
            Op::Fill(rrect(0.5, 4.6, 2.1, 1.4, 0.5)),
            Op::Clear(circle(0.0, -4.6, 1.25)),
        ],
        "wifi.slash" => {
            let (cx, cy) = (0.0, 5.0);
            let mut arcs = Vec::new();
            for r in [3.6f32, 6.8, 10.0] {
                let mut pb = PathBuilder::new();
                arc(&mut pb, cx, cy, r, deg(-135.0), deg(-45.0), true);
                arcs.push(Op::Stroke(pb.finish()?, 1.7));
            }
            arcs.push(Op::Fill(circle(cx, cy - 0.4, 1.35)));
            let slash = polyline(&[(-5.8, -6.4), (5.8, 6.6)]);
            arcs.push(Op::ClearStroke(slash.clone(), 4.2));
            arcs.push(Op::Stroke(slash, 1.6));
            arcs
        }
        "arrow.clockwise" => {
            let (cx, cy, r) = (0.0, 0.9, 5.4);
            let mut pb = PathBuilder::new();
            arc(&mut pb, cx, cy, r, deg(-50.0), deg(262.0), true);
            let ring = pb.finish()?;
            let head = rounded_polygon(
                &[(2.6, cy - r), (-0.9, cy - r - 3.0), (-0.9, cy - r + 3.0)],
                &[0.5],
            );
            vec![Op::Stroke(ring, 1.7), Op::Fill(head)]
        }
        _ => return None,
    };
    Some(v)
}

/// Малює значок `name` з центром у `center` (pt у системі `ts`; `ts` — лише масштаб і зсув)
/// кольором `color` з прозорістю `alpha`. Невідома назва — нічого не малює й повертає false.
pub fn draw_icon(
    pm: &mut Pixmap,
    name: &str,
    ts: Transform,
    center: (f32, f32),
    color: Rgb,
    alpha: f32,
) -> bool {
    let Some(ops) = ops(name) else {
        return false;
    };
    if alpha <= 0.0 {
        return true;
    }
    let k = ts.sx;
    let (px, py) = (ts.sx * center.0 + ts.tx, ts.sy * center.1 + ts.ty);
    let half = 11.0 * k;
    let (ox, oy) = ((px - half).floor(), (py - half).floor());
    let size = (2.0 * half).ceil() as u32 + 2;
    let Some(mut layer) = Pixmap::new(size, size) else {
        return true;
    };
    let lt = Transform::from_row(k, 0.0, 0.0, ts.sy, px - ox, py - oy);
    let mut paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    paint.set_color_rgba8(255, 255, 255, 255);
    let mut clear = paint.clone();
    clear.blend_mode = BlendMode::Clear;
    let stroke = |w: f32| Stroke {
        width: w,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    for op in &ops {
        match op {
            Op::Fill(p) => layer.fill_path(p, &paint, FillRule::Winding, lt, None),
            Op::Stroke(p, w) => layer.stroke_path(p, &paint, &stroke(*w), lt, None),
            Op::Clear(p) => layer.fill_path(p, &clear, FillRule::Winding, lt, None),
            Op::ClearStroke(p, w) => layer.stroke_path(p, &clear, &stroke(*w), lt, None),
        }
    }
    crate::render::blend_coverage(
        pm,
        layer.data(),
        size as usize,
        size as usize,
        4,
        ox as i32,
        oy as i32,
        color,
        alpha,
    );
    true
}
