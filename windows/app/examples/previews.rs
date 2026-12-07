//! Перевірка вигляду без вікон: панель на всіх сторінках → PNG (як `Voice --png` у Mac-версії), трьома мовами.
//!   cargo run -p voice --example previews -- <тека>
//! Диктовки — з history.jsonl у VOICE_DATA_DIR (або набір-приклад, якщо там порожньо).
use egui_kittest::Harness;
use std::collections::HashSet;
use voice::i18n::{set_lang, Lang};
use voice::model::{Phase, TriggerKey, UpdateView};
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
        key_tail: Some("9f3c1a".into()),
        snapshot: true,
        ..Default::default()
    };
    setup(&mut m);
    let retrying = HashSet::new();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(voice::ui::panel::WIDTH + 16.0, 1100.0))
        .with_pixels_per_point(2.0)
        .with_accessibility_check(false)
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
    // українською — без суфікса, англійською й російською — «_en», «_ru»
    for lang in Lang::ALL {
        set_lang(lang);
        let sfx = if lang == Lang::Uk { String::new() } else { format!("_{}", lang.id()) };
        render(&dir, &format!("menu{sfx}"), &store, |_| {});
        render(&dir, &format!("menu_stats{sfx}"), &store, |m| m.page = Page::Stats);
        render(&dir, &format!("menu_credit{sfx}"), &store, |m| {
            m.page = Page::Credit;
            m.credit_input = "49,72".into();
        });
        render(&dir, &format!("menu_recording{sfx}"), &store, |m| m.phase = Phase::Recording);
        render(&dir, &format!("menu_nokey{sfx}"), &empty, |m| m.key_tail = None);
        render(&dir, &format!("menu_nomic{sfx}"), &empty, |m| m.mic_ok = false);
        // нова версія: є, завантажується, ставиться, не вдалося
        render(&dir, &format!("menu_update{sfx}"), &store, |m| m.update = UpdateView::Available("1.3.0".into()));
        render(&dir, &format!("menu_update_downloading{sfx}"), &store, |m| m.update = UpdateView::Downloading("1.3.0".into(), 45));
        render(&dir, &format!("menu_update_installing{sfx}"), &store, |m| m.update = UpdateView::Installing("1.3.0".into()));
        render(&dir, &format!("menu_update_failed{sfx}"), &store, |m| m.update = UpdateView::Failed("1.3.0".into()));
    }
    set_lang(Lang::Uk);
}
