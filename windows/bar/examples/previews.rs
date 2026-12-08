//! Смужка в усіх станах → PNG, як `renderPreviews` (bar_…) у Preview.swift: кожен кадр двічі — на світлому
//! й темному тлі, @2x. Плюс bar_icons.png (усі значки) і час малювання кадру.
//!
//!   cargo run -p voice-bar --release --example previews -- <тека> [масштаб]
//!
//! Масштаб — пікселів на pt (типово 2, як PNG з Mac; 1, 1.25, 1.5 — як на Windows за 100/125/150 %).
use std::time::Instant;
use voice_bar::sample::feed_sample;
use voice_bar::tiny_skia::{
    Color, GradientStop, LinearGradient, Paint, Pixmap, PixmapPaint, Point, Rect, SpreadMode,
    Transform,
};
use voice_bar::{BarModel, BarPlace, BarRenderer, BarState, BarStyle, BarTint, PANEL_SIZE};

fn ua_plural<'a>(n: i64, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    let (m10, m100) = (n % 10, n % 100);
    if m10 == 1 && m100 != 11 {
        one
    } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
        few
    } else {
        many
    }
}

fn words_text(n: i64) -> String {
    format!("{n} {}", ua_plural(n, "слово", "слова", "слів"))
}

/// Кадри з Preview.swift: назва, модель, момент.
fn frames() -> Vec<(String, BarModel, f64)> {
    let mut out = Vec::new();
    let mut bar = |name: &str, setup: &dyn Fn(&mut BarModel) -> f64| {
        let mut m = BarModel::new();
        let t = setup(&mut m);
        out.push((name.to_string(), m, t));
    };
    bar("0_appear", &|m| {
        feed_sample(m, 0.12);
        m.set(BarState::Recording, 0.0, true);
        0.12
    });
    for (i, style) in BarStyle::ALL.into_iter().enumerate() {
        bar(&format!("1{i}_rec_{}", style.as_str()), &|m| {
            m.style = style;
            feed_sample(m, 3.4);
            m.set(BarState::Recording, 0.0, true);
            3.4
        });
    }
    bar("2_transcribing", &|m| {
        m.set(BarState::Recording, 0.0, true);
        m.set(BarState::Transcribing, 3.0, false);
        3.75
    });
    bar("3_done", &|m| {
        m.set(BarState::Transcribing, 0.0, true);
        m.set(BarState::Done(words_text(23)), 1.0, false);
        1.6
    });
    bar("4_error", &|m| {
        m.set(
            BarState::message(
                "exclamationmark.triangle.fill",
                BarTint::Warning,
                "Немає зв'язку",
                Some("запис збережено"),
            ),
            0.0,
            true,
        );
        0.8
    });
    bar("5_cancel", &|m| {
        m.set(
            BarState::message(
                "xmark",
                BarTint::Neutral,
                "Скасовано",
                Some("запис в історії"),
            ),
            0.0,
            true,
        );
        0.8
    });
    bar("6_clipboard", &|m| {
        m.set(
            BarState::message(
                "doc.on.clipboard",
                BarTint::Accent,
                "Текст у буфері",
                Some("встав ⌘V"),
            ),
            0.0,
            true,
        );
        0.8
    });
    bar("7_hiding", &|m| {
        m.set(BarState::Done(words_text(5)), 0.0, true);
        m.start_hide(1.0);
        1.1
    });
    // місця смужки: капсула тулиться до свого краю (у кутку — і до бічного), вгорі з'являється згори
    for place in BarPlace::ALL {
        bar(&format!("p_{}", place.as_str()), &|m| {
            m.place = place;
            m.set(BarState::Recording, 0.0, true);
            m.set(BarState::Done(words_text(23)), 1.0, false);
            1.6
        });
    }
    bar("p_top_appear", &|m| {
        m.place = BarPlace::TopLeft;
        m.set(BarState::Recording, 0.0, true);
        0.12
    });
    out
}

fn background(pm: &mut Pixmap, y: f32, h: f32, from: f32, to: f32) {
    let w = pm.width() as f32;
    let stops = vec![
        GradientStop::new(0.0, Color::from_rgba(from, from, from, 1.0).unwrap()),
        GradientStop::new(1.0, Color::from_rgba(to, to, to, 1.0).unwrap()),
    ];
    let shader = LinearGradient::new(
        Point::from_xy(0.0, y),
        Point::from_xy(w, y + h),
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap();
    let paint = Paint {
        shader,
        ..Default::default()
    };
    pm.fill_rect(
        Rect::from_xywh(0.0, y, w, h).unwrap(),
        &paint,
        Transform::identity(),
        None,
    );
}

/// Кадр на світлому (угорі) і темному (внизу) тлі, як у Preview.swift.
fn on_backgrounds(bar: &Pixmap) -> Pixmap {
    let (w, h) = (bar.width(), bar.height());
    let mut out = Pixmap::new(w, h * 2).unwrap();
    background(&mut out, 0.0, h as f32, 0.97, 0.86);
    background(&mut out, h as f32, h as f32, 0.22, 0.07);
    out.draw_pixmap(
        0,
        0,
        bar.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    out.draw_pixmap(
        0,
        h as i32,
        bar.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    out
}

/// Середній час кадру, мс. `step` — на скільки секунд зсувати час між кадрами (0 — той самий кадр).
fn bench(
    r: &mut BarRenderer,
    m: &BarModel,
    t: f64,
    step: f64,
    w_pt: f32,
    h_pt: f32,
    scale: f32,
) -> f64 {
    let mut pm = Pixmap::new((w_pt * scale) as u32, (h_pt * scale) as u32).unwrap();
    for _ in 0..20 {
        r.render_into(m, t, &mut pm, scale);
    }
    let n = 300;
    let start = Instant::now();
    for i in 0..n {
        r.render_into(m, t + i as f64 * step, &mut pm, scale);
    }
    start.elapsed().as_secs_f64() * 1000.0 / n as f64
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args().nth(1).unwrap_or_else(|| "previews".into());
    let scale: f32 = match std::env::args().nth(2) {
        Some(s) => s.parse()?,
        None => 2.0,
    };
    std::fs::create_dir_all(&dir)?;
    let (pw, ph) = PANEL_SIZE;
    let (wpx, hpx) = ((pw * scale).round() as u32, (ph * scale).round() as u32);
    let mut r = BarRenderer::new();
    if !BarModel::new().fonts().has_text() {
        eprintln!("увага: системних шрифтів не знайдено — текст не малюється");
    }
    let frames = frames();
    for (name, m, t) in &frames {
        let bar = r.render(m, *t, wpx, hpx, scale);
        let path = format!("{dir}/bar_{name}.png");
        on_backgrounds(&bar).save_png(&path)?;
        println!("{path}");
    }

    // усі значки
    let names = voice_bar::icons::NAMES;
    let mut sheet = Pixmap::new(wpx, hpx / 2 * names.len() as u32).unwrap();
    let sheet_h = sheet.height() as f32;
    background(&mut sheet, 0.0, sheet_h, 0.22, 0.07);
    for (i, name) in names.iter().enumerate() {
        let mut m = BarModel::new();
        let tint = [
            BarTint::Success,
            BarTint::Warning,
            BarTint::Neutral,
            BarTint::Accent,
        ][i % 4];
        m.set(
            BarState::message(name, tint, name, Some("значок")),
            0.0,
            true,
        );
        let bar = r.render(&m, 2.0, wpx, hpx, scale);
        let y = i as i32 * (hpx / 2) as i32 - (hpx / 4) as i32 + (4.0 * scale) as i32;
        sheet.draw_pixmap(
            0,
            y,
            bar.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    let path = format!("{dir}/bar_icons.png");
    sheet.save_png(&path)?;
    println!("{path}");

    // час кадру: уся панель 460×96 pt і тісне полотно 260×44 pt; час іде, як на екрані
    // (запис і «розпізнаю» рухаються; зникнення — той самий кадр, бо за 0,26 с воно скінчилося б)
    println!("\nчас кадру @{scale}x, мс{:>12}460×96 pt   260×44 pt", "");
    for (name, m, t) in &frames {
        let step = if name.contains("hiding") {
            0.0
        } else {
            1.0 / 600.0
        };
        let full = bench(&mut r, m, *t, step, pw, ph, scale);
        let tight = bench(&mut r, m, *t, step, 260.0, 44.0, scale);
        println!("  {name:<24} {full:>8.3} {tight:>11.3}");
    }
    // найгірше: поява повідомлення — пружина міняє масштаб, тож гліфи щокадру растеризуються наново
    let mut m = BarModel::new();
    m.set(
        BarState::message(
            "exclamationmark.triangle.fill",
            BarTint::Warning,
            "Немає зв'язку",
            Some("запис збережено"),
        ),
        0.0,
        true,
    );
    let full = bench(&mut r, &m, 0.0, 0.5 / 300.0, pw, ph, scale);
    let tight = bench(&mut r, &m, 0.0, 0.5 / 300.0, 260.0, 44.0, scale);
    println!("  {:<24} {full:>8.3} {tight:>11.3}", "поява повідомлення");
    Ok(())
}
