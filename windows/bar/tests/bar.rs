use std::sync::Arc;
use voice_bar::sample::{feed_sample, sample_frame, SAMPLE_STEP};
use voice_bar::{
    clock, default_center, icons, place_center, render, BarModel, BarPlace, BarRenderer, BarState, BarStyle,
    BarTint, Fonts, SpectrumTape, CAPSULE_SIDE, PANEL_SIZE,
};

fn alpha_at(pm: &voice_bar::tiny_skia::Pixmap, x: u32, y: u32) -> u8 {
    pm.pixel(x, y).unwrap().alpha()
}

#[test]
fn width_springs_from_half() {
    let mut m = BarModel::with_fonts(Arc::new(Fonts::empty()));
    m.set(BarState::Recording, 10.0, true);
    assert!((m.width(10.0) - 126.0).abs() < 0.01);
    assert!(m.width(10.25) > 252.0, "пружина перелітає");
    assert_eq!(m.width(10.5), 252.0);
    // зміна стану без появи — від поточної ширини
    m.set(BarState::Transcribing, 11.0, false);
    assert_eq!(m.width(11.0), 252.0);
    assert_eq!(m.width(12.0), 168.0);
}

#[test]
fn look_appears_and_hides() {
    let mut m = BarModel::with_fonts(Arc::new(Fonts::empty()));
    m.set(BarState::Transcribing, 0.0, true);
    let l = m.look(0.0);
    assert_eq!(l.alpha, 0.0);
    assert!((l.scale - 0.62).abs() < 1e-4 && (l.dy - 12.0).abs() < 1e-4);
    let l = m.look(1.0);
    assert_eq!((l.scale, l.alpha, l.dx, l.dy), (1.0, 1.0, 0.0, 0.0));
    m.start_hide(2.0);
    m.start_hide(2.1); // другий раз не зсуває
    assert_eq!(m.hide_at(), Some(2.0));
    assert!(m.hiding() && !m.hide_finished(2.2) && m.hide_finished(2.27));
    assert_eq!(m.look(2.22).alpha, 0.0);
    // show на видимій, але схованій смужці — поява наново
    m.show(BarState::Recording, 3.0, true);
    assert!(!m.hiding());
    assert_eq!(m.look(3.0).alpha, 0.0);
}

#[test]
fn warning_shakes() {
    let mut m = BarModel::with_fonts(Arc::new(Fonts::empty()));
    m.set(
        BarState::message(
            "exclamationmark.triangle.fill",
            BarTint::Warning,
            "Немає зв'язку",
            None,
        ),
        0.0,
        true,
    );
    assert!(m.look(0.03).dx.abs() > 1.0);
    assert_eq!(m.look(0.6).dx, 0.0);
}

#[test]
fn message_width_is_clamped() {
    let m = BarModel::with_fonts(Arc::new(Fonts::empty()));
    let short = BarState::message("xmark", BarTint::Neutral, "Ok", None);
    assert_eq!(m.width_for(&short, BarStyle::Tape), 130.0);
    let long = BarState::message(
        "xmark",
        BarTint::Neutral,
        &"дуже довгий заголовок ".repeat(10),
        Some("і подробиця"),
    );
    assert_eq!(m.width_for(&long, BarStyle::Tape), 420.0);
    assert_eq!(
        m.width_for(&BarState::Done(String::new()), BarStyle::Tape),
        150.0
    );
}

#[test]
fn levels_smooth_and_fill_slots() {
    let mut m = BarModel::with_fonts(Arc::new(Fonts::empty()));
    m.begin_recording(5.0);
    let mut t = 5.0;
    while t < 6.0 {
        m.level(0.8, t, None);
        t += 0.02;
    }
    let fast = m.levels.fast(t);
    let slow = m.levels.slow(t);
    assert!(fast > 0.75 && fast <= 0.8, "{fast}");
    assert!(slow > 0.5 && slow < fast, "{slow}");
    assert!(m.levels.slots().len() >= 14);
    assert!(m.levels.slot_level(10) > 0.7);
    assert_eq!(m.levels.slot_level(-1), 0.0);
    // без нових відліків гасне
    assert!(m.levels.fast(t + 1.0) < 0.2);
}

#[test]
fn spectrum_tape_shifts_columns() {
    let mut tape = SpectrumTape::new();
    assert!(!tape.has_image());
    let mut bands = [0.0f32; voice_bar::BANDS];
    bands[0] = 1.0; // найнижча смуга — нижній рядок
    tape.add(&bands, 1.0);
    tape.add(&bands, 1.02);
    assert!(tape.has_image());
    let w = SpectrumTape::COLUMNS;
    let px = tape.pixels();
    let bottom_right = ((SpectrumTape::ROWS - 1) * w + w - 1) * 4;
    assert_eq!(px[bottom_right + 3], 255);
    assert_eq!(px[(w - 1) * 4 + 3], 0, "угорі тиша");
    // останній стовпчик: 0.65·1 + 0.35·1 = 1 → майже біле; попередній: 0.65 → між жаром і бурштином
    assert_eq!(&px[bottom_right..bottom_right + 4], &[255, 247, 234, 255]);
    assert_eq!(px[bottom_right - 4 + 2], 51);
    tape.reset();
    assert!(!tape.has_image() && tape.pixels().iter().all(|&v| v == 0));
    assert_eq!(SpectrumTape::heat(0.0).3, 0.0);
    assert_eq!(SpectrumTape::heat(1.0).3, 1.0);
}

#[test]
fn sample_feeds_like_swift() {
    let mut m = BarModel::with_fonts(Arc::new(Fonts::empty()));
    feed_sample(&mut m, 3.4);
    assert!(m.spectrum.has_image());
    assert!(m.spectrum.last_t() > 3.38 && m.spectrum.last_t() <= 3.4);
    assert_eq!(sample_frame(0.0).level, 0.34);
    assert_eq!(sample_frame(SAMPLE_STEP * 1.5).level, 0.35);
}

#[test]
fn clock_and_center() {
    assert_eq!(clock(-1.0), "0:00");
    assert_eq!(clock(3.4), "0:03");
    assert_eq!(clock(125.0), "2:05");
    assert_eq!(default_center(460.0, 96.0), (230.0, 52.0));
    assert_eq!(default_center(260.0, 44.0), (130.0, 22.0));
}

#[test]
fn places() {
    for p in BarPlace::ALL {
        assert_eq!(BarPlace::parse(p.as_str()), Some(p));
    }
    assert_eq!(BarPlace::parse("middle"), None);
    assert_eq!(BarPlace::default(), BarPlace::BottomCenter);

    let mut m = BarModel::with_fonts(Arc::new(Fonts::empty()));
    m.show(BarState::Recording, 0.0, false);
    let t = 5.0; // пружина ширини вже дійшла: 252 pt
    let w = m.width(t);
    assert!((w - 252.0).abs() < 0.01);
    // внизу посередині — як завжди
    assert_eq!(place_center(&m, t, 460.0, 96.0), default_center(460.0, 96.0));
    // кути: бік капсули за 20 pt від краю панелі, верх/низ — за 24 pt
    m.place = BarPlace::TopLeft;
    let (x, y) = place_center(&m, t, 460.0, 96.0);
    assert!((x - w / 2.0 - CAPSULE_SIDE).abs() < 0.01 && (y - 44.0).abs() < 0.01);
    m.place = BarPlace::BottomRight;
    let (x, y) = place_center(&m, t, 460.0, 96.0);
    assert!((x + w / 2.0 - (460.0 - CAPSULE_SIDE)).abs() < 0.01 && (y - 52.0).abs() < 0.01);
    // поява: внизу виїжджає знизу (dy > 0), вгорі — згори (dy < 0)
    m.place = BarPlace::BottomCenter;
    m.show(BarState::Recording, 10.0, false);
    assert!(m.look(10.1).dy > 0.0);
    m.place = BarPlace::TopCenter;
    assert!(m.look(10.1).dy < 0.0);
}

fn panel_px(scale: f32) -> (u32, u32) {
    ((PANEL_SIZE.0 * scale) as u32, (PANEL_SIZE.1 * scale) as u32)
}

#[test]
fn renders_capsule_on_transparent() {
    for style in BarStyle::ALL {
        let mut m = BarModel::new();
        m.style = style;
        feed_sample(&mut m, 2.0);
        m.set(BarState::Recording, 0.0, true);
        for scale in [1.0, 1.5, 2.0] {
            let (w, h) = panel_px(scale);
            let pm = render(&m, 2.0, w, h, scale);
            assert_eq!((pm.width(), pm.height()), (w, h));
            assert_eq!(alpha_at(&pm, 0, 0), 0, "кут прозорий");
            assert_eq!(alpha_at(&pm, w - 1, 0), 0);
            // центр капсули — суцільний
            assert_eq!(alpha_at(&pm, w / 2, (52.0 * scale) as u32), 255);
            // під капсулою — тінь
            let below = alpha_at(&pm, w / 2, ((52.0 + 24.0) * scale) as u32);
            assert!(below > 20 && below < 200, "{below}");
        }
    }
}

#[test]
fn renders_every_state_and_icon_without_fonts() {
    let fonts = Arc::new(Fonts::empty());
    let mut r = BarRenderer::new();
    let mut states = vec![
        BarState::Recording,
        BarState::Transcribing,
        BarState::Done("5 слів".into()),
        BarState::Done(String::new()),
    ];
    for (i, name) in icons::NAMES
        .iter()
        .chain(["unknown.symbol"].iter())
        .enumerate()
    {
        let tint = [
            BarTint::Success,
            BarTint::Warning,
            BarTint::Neutral,
            BarTint::Accent,
        ][i % 4];
        states.push(BarState::message(name, tint, name, Some("подробиця")));
    }
    for s in states {
        let mut m = BarModel::with_fonts(fonts.clone());
        m.set(s, 0.0, true);
        for t in [0.0, 0.05, 0.3, 1.0] {
            let pm = r.render(&m, t, 920, 192, 2.0);
            if t >= 0.14 {
                assert_eq!(alpha_at(&pm, 460, 104), 255);
            }
        }
        // дуже мале й порожнє полотно не падає
        let _ = r.render(&m, 1.0, 1, 1, 2.0);
        let _ = r.render(&m, 1.0, 100, 30, 1.0);
        let _ = r.render(&m, 1.0, 100, 30, 0.0);
    }
}

#[test]
fn icons_draw_something() {
    for name in icons::NAMES {
        let mut pm = voice_bar::tiny_skia::Pixmap::new(40, 40).unwrap();
        let ts = voice_bar::tiny_skia::Transform::from_scale(2.0, 2.0);
        assert!(icons::draw_icon(
            &mut pm,
            name,
            ts,
            (10.0, 10.0),
            voice_bar::colors::AMBER,
            1.0
        ));
        let covered = pm.pixels().iter().filter(|p| p.alpha() > 128).count();
        assert!(covered > 40, "{name}: {covered}");
    }
    let mut pm = voice_bar::tiny_skia::Pixmap::new(40, 40).unwrap();
    assert!(!icons::draw_icon(
        &mut pm,
        "nope",
        voice_bar::tiny_skia::Transform::identity(),
        (10.0, 10.0),
        voice_bar::colors::AMBER,
        1.0
    ));
}

#[test]
fn hidden_bar_is_empty() {
    let mut m = BarModel::new();
    m.set(BarState::Done("1 слово".into()), 0.0, true);
    m.start_hide(1.0);
    let pm = render(&m, 1.3, 920, 192, 2.0);
    assert!(pm.pixels().iter().all(|p| p.alpha() == 0));
    let half = render(&m, 1.11, 920, 192, 2.0);
    let a = alpha_at(&half, 460, 104);
    assert!(a > 100 && a < 160, "{a}");
}
