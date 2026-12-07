//! Перевірка вигляду вікон «Історія» і «Звуки» без вікон → PNG (як `Voice --png` у Mac-версії).
//!   VOICE_DATA_DIR="$HOME/Library/Application Support/Voice" cargo run -p voice --example previews_windows -- <тека>
//! Диктовки — справжні з history.jsonl у VOICE_DATA_DIR (лише читання) плюс кілька станів для показу:
//! нерозпізнана, та, що розпізнається, і скасована. Якщо історії немає — набір-приклад.
use egui_kittest::Harness;
use voice::model::{Cue, TriggerKey};
use voice::ui::history::{history_ui, HistoryState, PlaybackInfo, Waveforms};
use voice::ui::sounds::{sounds_ui, SoundsState};
use voice_core::history::{Entry, EntryStatus, HistoryStore};

fn demo_entries() -> Vec<Entry> {
    let mut real = HistoryStore::default();
    real.read_only = true; // лише читання: нічого не пише в теку даних
    real.load();
    let mut list: Vec<Entry> = real.entries.iter().filter(|e| e.status != EntryStatus::Discarded).take(5).cloned().collect();
    let now = voice_core::time::now();
    if list.is_empty() {
        let texts = [
            "Так, смотри, хочу внести какие-то правки в это приложение: во-первых, поменяй фон на более нейтральный, а во-вторых, почини кнопку «Готово».",
            "Окей, что там по этим трём фичам, которые мы обсуждали вчера?",
            "И дай мне сообщение кратко на украинском.",
        ];
        for (i, t) in texts.iter().enumerate() {
            let mut e = Entry::new(format!("sample-{i}"), now - chrono::Duration::minutes(11 + 9 * i as i64), EntryStatus::Pasted);
            e.text = Some(t.to_string());
            e.audio_s = 6.0 + i as f64 * 3.0;
            e.app_name = Some(["Warp", "Telegram", "Chrome"][i].into());
            e.total_ms = Some(2400);
            list.push(e);
        }
    }
    let some_audio = list.iter().find(|e| e.has_audio()).and_then(|e| e.audio_file.clone());
    let mut failed = Entry::new("demo-failed".into(), now - chrono::Duration::seconds(90), EntryStatus::Failed);
    failed.audio_s = 14.2;
    failed.error = Some("Немає зв'язку".into());
    failed.app_name = Some("Firefox".into());
    failed.app_bundle = Some("org.mozilla.firefox".into());
    failed.audio_file = some_audio.clone();
    let mut trans = Entry::new("demo-trans".into(), now, EntryStatus::Transcribing);
    trans.audio_s = 6.4;
    trans.app_name = Some("Термінал".into());
    trans.app_bundle = Some("com.apple.Terminal".into());
    let mut cancelled = Entry::new("demo-cancel".into(), now - chrono::Duration::seconds(400), EntryStatus::Cancelled);
    cancelled.audio_s = 3.1;
    cancelled.app_name = Some("Термінал".into());
    cancelled.app_bundle = Some("com.apple.Terminal".into());
    cancelled.audio_file = some_audio;
    list.extend([failed, trans, cancelled]);
    list
}

fn harness_png(dir: &str, name: &str, size: egui::Vec2, mut app: impl FnMut(&mut egui::Ui)) {
    let mut harness = Harness::builder().with_size(size).with_pixels_per_point(2.0).wgpu().build_ui(move |ui| {
        if ui.ctx().cumulative_pass_nr() == 0 {
            voice::theme::install_fonts(ui.ctx());
            voice::theme::install_style(ui.ctx());
        }
        // на весь «екран», без поля, яке kittest додає навколо
        let full = ui.ctx().content_rect();
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(full));
        child.set_clip_rect(full);
        app(&mut child);
    });
    for _ in 0..4 {
        harness.step();
    }
    let img = harness.render().expect("render");
    let path = format!("{dir}/{name}");
    img.save(&path).expect("save");
    println!("{path}");
}

fn history(dir: &str, name: &str, store: &HistoryStore, waves: &Waveforms, size: egui::Vec2, setup: impl Fn(&mut HistoryState)) {
    let mut st = HistoryState::default();
    setup(&mut st);
    harness_png(dir, name, size, move |ui| {
        let mut out = Vec::new();
        history_ui(ui, store, &mut st, waves, PlaybackInfo::default(), TriggerKey::RIGHT_ALT.title, true, &mut out);
    });
}

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| "previews".into());
    std::fs::create_dir_all(&dir).unwrap();

    let mut shown = HistoryStore::default();
    shown.preview(demo_entries());
    let waves = Waveforms::new();
    waves.preload(&shown.entries);
    let size = egui::vec2(940.0, 640.0);
    let first_text = shown.entries.iter().find(|e| e.has_text()).map(|e| e.id.clone());
    history(&dir, "history.png", &shown, &waves, size, |st| {
        st.select(first_text.clone());
        st.toast = Some("Скопійовано".into());
    });
    history(&dir, "history_failed.png", &shown, &waves, size, |st| st.select(Some("demo-failed".into())));

    // «Звуки»: обрано «Тихі клацання», у «Кришталевих» світиться пад «Старт» (без справжнього звуку)
    let mut st = SoundsState::new("ticks", 0.15);
    st.playing = Some(("glass", Cue::Start));
    st.playing_until = f64::MAX;
    harness_png(&dir, "sounds.png", egui::vec2(860.0, 760.0), move |ui| {
        let mut out = Vec::new();
        sounds_ui(ui, &mut st, true, &mut out);
    });

    let mut empty = HistoryStore::default();
    empty.preview(Vec::new());
    history(&dir, "history_empty.png", &empty, &Waveforms::new(), egui::vec2(940.0, 560.0), |_| {});

    if std::env::args().any(|a| a == "--live") {
        live_checks(&dir, &shown);
    }
}

// MARK: - Перевірка живого вікна (`-- <тека> --live`): прокрутка, пошук, клавіші, кліки

struct LiveHistory {
    st: HistoryState,
    out: Vec<voice::ui::history::HistoryAction>,
}

fn click(h: &Harness<'_, impl Sized>, pos: egui::Pos2) {
    h.hover_at(pos);
    h.drag_at(pos);
    h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
}

fn live_checks(dir: &str, store: &HistoryStore) {
    use egui::{Key, Modifiers};
    use voice::ui::history::history_keys;
    let waves = Waveforms::new();
    let mut h = Harness::builder()
        .with_size(egui::vec2(940.0, 640.0))
        .with_pixels_per_point(2.0)
        .with_step_dt(1.0 / 60.0)
        .wgpu()
        .build_ui_state(
            |ui, s: &mut LiveHistory| {
                if ui.ctx().cumulative_pass_nr() == 0 {
                    voice::theme::install_fonts(ui.ctx());
                    voice::theme::install_style(ui.ctx());
                }
                history_keys(ui.ctx(), store, &mut s.st, &mut s.out);
                let full = ui.ctx().content_rect();
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(full));
                child.set_clip_rect(full);
                let info = PlaybackInfo { progress: 0.4, position: 3.0 };
                history_ui(&mut child, store, &mut s.st, &waves, info, TriggerKey::RIGHT_ALT.title, false, &mut s.out);
            },
            LiveHistory { st: HistoryState::default(), out: Vec::new() },
        );
    h.run_steps(3);
    // хвилі рахуються у фоні — дочекатися
    std::thread::sleep(std::time::Duration::from_millis(400));
    h.run_steps(3);
    let sel = |h: &Harness<'_, LiveHistory>| h.state().st.selected_id.clone();
    println!("start: selected={:?}", sel(&h));
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    println!("↓: selected={:?}", sel(&h));
    h.key_press(Key::Space);
    h.run_steps(1);
    h.key_press(Key::ArrowUp);
    h.run_steps(1);
    h.key_press(Key::Enter);
    h.run_steps(1);
    h.event(egui::Event::Copy);
    h.run_steps(1);
    println!("actions after Space/↑/Enter/Ctrl+C: {:?}", h.state().out);
    h.state_mut().out.clear();
    // клік по четвертому рядку (диктовка з текстом), подвійний клік — копіювати; Ctrl+C — теж
    click(&h, egui::pos2(200.0, 520.0));
    h.run_steps(1);
    click(&h, egui::pos2(200.0, 520.0));
    h.run_steps(2);
    println!("double click row 4: {:?}", h.state().out);
    h.event(egui::Event::Copy);
    h.run_steps(1);
    println!("double click row 4 + Ctrl+C: selected={:?} actions={:?}", sel(&h), h.state().out);
    h.state_mut().out.clear();
    std::thread::sleep(std::time::Duration::from_millis(600));
    h.run_steps(2);
    h.render().expect("render").save(format!("{dir}/history_live_text.png")).expect("save");
    println!("{dir}/history_live_text.png");
    // клік по третьому рядку стрічки (скасований запис)
    click(&h, egui::pos2(200.0, 440.0));
    h.run_steps(2);
    println!("click row 3: selected={:?}", sel(&h));
    // програвання: playing_id і клік по хвилі
    let id = sel(&h).unwrap_or_default();
    h.state_mut().st.playing_id = Some(id.clone());
    click(&h, egui::pos2(700.0, 144.0));
    h.run_steps(2);
    println!("click on wave: {:?}", h.state().out);
    h.state_mut().out.clear();
    // Ctrl+F і пошук
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run_steps(2);
    h.event(egui::Event::Text("firefox".into()));
    h.run_steps(2);
    println!("Ctrl+F + typing: query={:?}, visible={}", h.state().st.query, voice::ui::history::visible_entries(store, &h.state().st).len());
    h.key_press(Key::ArrowDown); // з пошуку — вниз по списку
    h.run_steps(2);
    h.state_mut().st.flash("Скопійовано");
    h.run_steps(2);
    let img = h.render().expect("render");
    img.save(format!("{dir}/history_live.png")).expect("save");
    println!("{dir}/history_live.png");

    // «Звуки»: ↓ — наступний набір (старт, за 0,75 с стоп), Enter — ще раз; клік по паду
    let mut h = Harness::builder()
        .with_size(egui::vec2(860.0, 760.0))
        .with_pixels_per_point(2.0)
        .wgpu()
        .build_ui_state(
            |ui, s: &mut (SoundsState, Vec<voice::ui::sounds::SoundsAction>)| {
                if ui.ctx().cumulative_pass_nr() == 0 {
                    voice::theme::install_fonts(ui.ctx());
                    voice::theme::install_style(ui.ctx());
                }
                voice::ui::sounds::sounds_keys(ui.ctx(), &mut s.0, &mut s.1);
                let full = ui.ctx().content_rect();
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(full));
                child.set_clip_rect(full);
                sounds_ui(&mut child, &mut s.0, false, &mut s.1);
            },
            (SoundsState::new("warm", 0.8), Vec::new()),
        );
    h.run_steps(3);
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    std::thread::sleep(std::time::Duration::from_millis(800));
    h.run_steps(2);
    println!("sounds ↓ (+0.8 s): selected={} actions={:?}", h.state().0.selected, h.state().1);
    h.state_mut().1.clear();
    // пад «Помилка» в першому рядку і повзунок гучності
    click(&h, egui::pos2(575.0, 203.0));
    h.run_steps(2);
    click(&h, egui::pos2(708.0, 142.0));
    h.run_steps(2);
    println!("pad + slider: playing={:?} volume={:.2} actions={:?}", h.state().0.playing, h.state().0.volume, h.state().1);
    let img = h.render().expect("render");
    img.save(format!("{dir}/sounds_live.png")).expect("save");
    println!("{dir}/sounds_live.png");
}
