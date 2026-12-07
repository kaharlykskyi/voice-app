//! Перевірка вигляду без вікон: панель на всіх сторінках → PNG (як `Voice --png` у Mac-версії).
//!   cargo run -p voice --example previews -- <тека>
//! Диктовки — з history.jsonl у VOICE_DATA_DIR (або набір-приклад, якщо там порожньо).
use egui_kittest::Harness;
use std::collections::HashSet;
use voice::model::{BarStyle, Phase, TriggerKey};
use voice::ui::panel::{panel_ui, Page, PanelModel};
use voice_core::history::{Entry, EntryStatus, HistoryStore};

fn sample_store() -> HistoryStore {
    let mut s = HistoryStore::default();
    s.read_only = true;
    s.load();
    if s.entries.is_empty() {
        let now = voice_core::time::now();
        let mut list = Vec::new();
        let texts = [
            "Так, смотри, хочу внести какие-то правки в это приложение: во-первых, поменяй фон на более нейтральный, а во-вторых, почини кнопку «Готово».",
            "Окей, что там по этим трём фичам, которые мы обсуждали вчера?",
            "И дай мне сообщение кратко на украинском.",
            "Вот эта инфа, им не надо, убери.",
            "Закинь все эти три файла в одну папку и назови её релиз.",
        ];
        for (i, t) in texts.iter().enumerate() {
            let ts = now - chrono::Duration::minutes(3 + 9 * i as i64);
            let mut e = Entry::new(format!("demo-{i}"), ts, EntryStatus::Pasted);
            e.text = Some(t.to_string());
            e.audio_s = 6.0 + i as f64 * 3.0;
            e.app_name = Some(["Warp", "Telegram", "Chrome", "Slack", "Термінал"][i].into());
            e.cost_usd = Some(0.001);
            list.push(e);
        }
        s.preview(list);
    }
    s
}

fn render(dir: &str, name: &str, store: &HistoryStore, setup: impl Fn(&mut PanelModel)) {
    let mut m = PanelModel {
        mic_ok: true,
        hotkey_ok: true,
        trigger: Some(TriggerKey::RIGHT_ALT),
        style: Some(BarStyle::Wave),
        sound_title: "Тихі клацання".into(),
        key_tail: Some("9f3c1a".into()),
        snapshot: true,
        ..Default::default()
    };
    setup(&mut m);
    let retrying = HashSet::new();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(voice::ui::panel::WIDTH + 16.0, 1100.0))
        .with_pixels_per_point(2.0)
        .wgpu()
        .build_ui(move |ui| {
            if ui.ctx().cumulative_pass_nr() == 0 {
                voice::theme::install_fonts(ui.ctx());
                voice::theme::install_style(ui.ctx());
            }
            let mut out = Vec::new();
            panel_ui(ui, &mut m, store, &retrying, &mut out);
        });
    for _ in 0..4 {
        harness.step();
    }
    let img = harness.render().expect("render");
    let path = format!("{dir}/{name}.png");
    img.save(&path).expect("save");
    println!("{path}");
}

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| "previews".into());
    std::fs::create_dir_all(&dir).unwrap();
    let store = sample_store();
    let empty = HistoryStore::default();
    render(&dir, "menu", &store, |_| {});
    render(&dir, "menu_settings", &store, |m| {
        m.page = Page::Settings;
        m.vocabulary_size = 24;
        m.login = true;
        m.audio_bytes = 124_000_000;
        m.audio_files = 312;
    });
    render(&dir, "menu_settings_small", &store, |m| {
        m.page = Page::Settings;
        m.max_height = 720.0;
    });
    render(&dir, "menu_settings_confirm", &store, |m| {
        m.page = Page::Settings;
        m.audio_bytes = 124_000_000;
        m.audio_files = 312;
        m.confirm = Some(voice::ui::panel::Confirm::DeleteAudio);
    });
    render(&dir, "menu_stats", &store, |m| m.page = Page::Stats);
    render(&dir, "menu_recording", &store, |m| m.phase = Phase::Recording);
    render(&dir, "menu_nokey", &empty, |m| m.key_tail = None);
    render(&dir, "menu_key", &empty, |m| {
        m.page = Page::Key;
        m.key_tail = None;
    });
    render(&dir, "menu_nomic", &empty, |m| m.mic_ok = false);
}
