//! Вікна «Історія», «Налаштування» і першого запуску: малювання — ui::history, ui::settings, ui::onboarding;
//! тут — зв'язок із програмою (прослуховування записів, повтор, копіювання, «‹ Назад» у панель).
use crate::audio::Playback;
use crate::controller::Controller;
use crate::gui::GuiWindow;
use crate::i18n::t;
use crate::ui::history::{self, HistoryAction, HistoryState, PlaybackInfo, Waveforms};
use crate::ui::{onboarding, settings};

/// Що вікна просять у оболонки.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    BackFromHistory,
}

pub struct WindowsUi {
    requests: Vec<Request>,
    history: HistoryState,
    waves: Waveforms,
    playback: Playback,
}

impl Default for WindowsUi {
    fn default() -> Self {
        WindowsUi { requests: Vec::new(), history: HistoryState::default(), waves: Waveforms::new(), playback: Playback::default() }
    }
}

impl WindowsUi {
    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    /// Вікно історії відкривають на конкретній диктовці (з панелі) — показати її.
    pub fn history_opened(&mut self, select: Option<String>) {
        if let Some(id) = select {
            self.history.query.clear();
            self.history.only_failed = false;
            self.history.select(Some(id));
        }
    }

    pub fn history_closed(&mut self, _ctl: &mut Controller) {
        self.playback.stop();
        self.history.playing_id = None;
    }

    pub fn paint_history(&mut self, w: &mut GuiWindow, ctl: &mut Controller) {
        // дограло до кінця — кнопка знову «грати»
        if self.history.playing_id.is_some() && !self.playback.playing() {
            self.history.playing_id = None;
            self.playback.stop();
        }
        self.history.retrying = ctl.retrying.clone();
        let play = PlaybackInfo { progress: self.playback.progress(), position: self.playback.position() };
        let trigger = crate::model::TriggerKey::by_id(&ctl.settings.trigger).title;
        let mut out = Vec::new();
        let (st, waves, store) = (&mut self.history, &self.waves, &ctl.store);
        w.paint(|ui| {
            history::history_keys(ui.ctx(), store, st, &mut out);
            history::history_ui(ui, store, st, waves, play, trigger, false, &mut out);
        });
        for a in out {
            match a {
                HistoryAction::Copy(id) => {
                    if let Some(e) = ctl.store.entry(&id).cloned() {
                        ctl.copy(&e);
                        self.history.flash(t("Скопійовано"));
                    }
                }
                HistoryAction::Retry(id) => {
                    ctl.retry(&id, false);
                    self.waves.forget(&id);
                }
                HistoryAction::Play(id) => {
                    if self.history.playing_id.as_deref() == Some(id.as_str()) {
                        self.playback.stop();
                        self.history.playing_id = None;
                    } else if let Some(f) = ctl.store.entry(&id).and_then(|e| e.audio_file.clone()) {
                        if self.playback.play(&f, 0.0) {
                            self.history.playing_id = Some(id);
                        }
                    }
                }
                HistoryAction::Seek(id, frac) => {
                    if self.history.playing_id.as_deref() == Some(id.as_str()) {
                        self.playback.seek(frac);
                    } else if let Some(f) = ctl.store.entry(&id).and_then(|e| e.audio_file.clone()) {
                        if self.playback.play(&f, frac) {
                            self.history.playing_id = Some(id);
                        }
                    }
                }
                HistoryAction::Reveal(id) => {
                    if let Some(f) = ctl.store.entry(&id).and_then(|e| e.audio_file.clone()) {
                        crate::platform::reveal(&f);
                    }
                }
                HistoryAction::Back => self.requests.push(Request::BackFromHistory),
            }
        }
        ctl.refresh();
    }

    pub fn paint_settings(&mut self, w: &mut GuiWindow, ctl: &mut Controller) {
        let mut out = Vec::new();
        let m = &mut ctl.prefs;
        w.paint(|ui| {
            settings::settings_keys(ui.ctx(), m, &mut out);
            settings::settings_ui(ui, m, &mut out);
        });
        for a in out {
            ctl.settings_action(a);
        }
    }

    pub fn paint_onboarding(&mut self, w: &mut GuiWindow, ctl: &mut Controller) {
        let mut out = Vec::new();
        let m = &mut ctl.onboarding;
        w.paint(|ui| onboarding::onboarding_ui(ui, m, &mut out));
        for a in out {
            ctl.onboarding_action(a);
        }
    }
}
