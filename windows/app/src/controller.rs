//! Voice: клавіші, запис → AssemblyAI → вставка, історія, захист записів, звуки, налаштування, перший запуск
//! (як App.swift на Mac).
//!
//! Захист записів: звук пишеться на диск із першої секунди; кожна диктовка одразу потрапляє в історію.
//! Не розпізналось — запис лишається з кнопкою «Спробувати ще», а коли повернеться інтернет, Voice
//! повторить сам. Впала програма посеред запису — при наступному запуску запис полагодиться і чекатиме в історії.
//! Звук диктовок займає не більше за ліміт із налаштувань: старіші записи видаляються самі (voice_core::cleanup).
//! Ключа немає — показується вікно першого запуску, і поки ключ не перевірено, Voice не диктує.
use crate::audio::Recorder;
use crate::barview::BarView;
use crate::i18n::{self, t, tf, Lang};
use crate::model::{BarStyle, Cue, Phase, TriggerKey, UpdateView};
use crate::platform::{self, KeyAction};
use crate::sounds::Sounds;
use crate::ui::onboarding::{self, OnboardingAction, OnboardingError, OnboardingModel};
use crate::ui::panel::{Action, Page, PanelModel};
use crate::ui::settings::{KeyEdit, KeyRow, KeyStatus, Section, SettingsAction, SettingsModel};
use crate::ui::sounds::{SoundsAction, SoundsState};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use voice_bar::{BarPlace, BarState, BarTint};
use voice_core::aai::{self, Failure, Outcome};
use voice_core::dictation::{dictate, dictation_language, LiveDictation};
use voice_core::history::{Engine, Entry, EntryStatus, HistoryStore};
use voice_core::keys::{self as keys, key_tail, load_keys, looks_like_key, save_key_first, start_index};
use voice_core::logic::{self, VoiceActivity};
use voice_core::settings::{CreditCheck, Settings, LANGUAGES};
use voice_core::text::{file_size, ua1, ua_plural};
use voice_core::time::{file_stamp, mono_now, ms_since, now};
use voice_core::vlog;
use voice_core::wav::{make_wav, repair_wav, wav_samples, WAV_RATE};

mod update;

pub const MAX_RECORDING_SECONDS: f64 = 600.0;
pub const MIN_RECORDING_SECONDS: f64 = 0.3;
pub const WARM_EVERY_SECONDS: f64 = 25.0;
pub const AUTO_RETRY_LIMIT: i64 = 3;

/// Події з інших потоків — їх обробляє головний.
#[derive(Debug)]
pub enum UserEvent {
    Key(KeyAction),
    Level(f32, f64, Vec<f32>),
    /// розпізнано (або ні): id диктовки, результат, коли почали, скільки звуку, чи це повтор (і чи сам)
    Recognized { id: String, out: Box<Outcome>, t0: f64, audio_s: f64, retry: Option<bool> },
    /// вставлено (true) чи лишилось у буфері (false); номер зміни буфера; для якої дії
    Delivered { pasted: bool, seq: u32, job: Deliver },
    KeyChecked(String, Option<bool>),
    /// перевірка ключа у вікні першого запуску
    OnboardingChecked(String, Option<bool>),
    Online(bool),
    /// оновлення: перевірено (Ok(None) — це найновіша), вручну чи само
    UpdateChecked { result: Result<Option<voice_core::update::Release>, String>, manual: bool },
    /// оновлення завантажується: відсотки
    UpdateProgress(u8),
    /// встановлювач завантажено й перевірено (шлях) або ні (чому)
    UpdateDownloaded(Result<std::path::PathBuf, String>),
    Tray(tray_icon::TrayIconEvent),
    Menu(tray_icon::menu::MenuEvent),
    Wake,
}

/// Що робити, коли вставка скінчилась.
#[derive(Debug, Clone)]
pub enum Deliver {
    /// після диктовки: оновити запис у історії
    Dictation { id: String, text: String, total_ms: i64, out: Box<Outcome>, file_cost: f64 },
    /// «Вставити останнє» / «Вставити» з панелі
    Again,
}

/// Як достукатись до головного потоку з будь-якого.
#[derive(Clone)]
pub struct Notifier(Arc<Mutex<winit::event_loop::EventLoopProxy<UserEvent>>>);

impl Notifier {
    pub fn new(p: winit::event_loop::EventLoopProxy<UserEvent>) -> Notifier {
        Notifier(Arc::new(Mutex::new(p)))
    }
    pub fn send(&self, e: UserEvent) {
        if let Ok(p) = self.0.lock() {
            let _ = p.send_event(e);
        }
    }
}

/// Відкладені справи головного потоку.
#[derive(Debug, Clone, PartialEq)]
enum Timer {
    RecTick,
    RestoreClipboard(u32),
    RetryPending,
    OnlineCheck,
    ClosePanel,
    /// перевірити оновлення (і наступна перевірка — за 6 год)
    UpdateCheck,
    /// поставити завантажене оновлення, щойно Voice нічого не робить
    UpdateInstall,
}

/// Що програма просить у оболонки (вікна, трей) після обробки події.
#[derive(Debug, Clone, PartialEq)]
pub enum ShellCmd {
    OpenPanel(Option<Page>),
    ClosePanel,
    TogglePanel,
    /// Ctrl+Alt+H, меню трею: показати або сховати
    OpenHistory,
    /// з панелі: відкрити (на цій диктовці)
    ShowHistory(Option<String>),
    CloseHistory,
    /// вікно «Налаштування» (на розділі; None — на тому, що був)
    OpenSettings(Option<Section>),
    CloseSettings,
    /// вікно першого запуску (ключа немає)
    OpenOnboarding,
    CloseOnboarding,
    /// змінилась мова інтерфейсу: перекласти меню трею й заголовки вікон
    LanguageChanged,
    TrayIcon(Phase),
    /// змінився стан оновлення: пункт «Оновити до …» у меню трею
    UpdateMenu,
    Quit,
}

pub struct Controller {
    pub notifier: Notifier,
    pub phase: Phase,
    pub settings: Settings,
    pub store: HistoryStore,
    pub sounds: Sounds,
    pub bar: BarView,
    pub panel: PanelModel,
    /// вікно «Налаштування»
    pub prefs: SettingsModel,
    pub settings_open: bool,
    /// вікно першого запуску
    pub onboarding: OnboardingModel,
    pub onboarding_open: bool,
    pub retrying: HashSet<String>,
    pub copied_at: Option<Instant>,
    pub shell: Vec<ShellCmd>,
    pub panel_open: bool,
    pub panel_closed_at: f64,
    recorder: Recorder,
    current: Option<String>,
    live: Option<Arc<LiveDictation>>,
    saved_clipboard: Option<platform::ClipSnapshot>,
    restore_pending: bool,
    rec_start_mono: f64,
    last_warm: f64,
    last_good_key: Option<String>,
    /// остання перевірка кожного ключа (за цей запуск) — позначки в списку ключів
    key_status: HashMap<String, KeyStatus>,
    online: bool,
    timers: Vec<(Instant, Timer)>,
    started: Instant,
    preview_until: Option<f64>,
    preview_transcribing: bool,
    /// оновлення: що показувати, знайдений випуск, перевірка в дорозі, завантажений встановлювач
    pub update: UpdateView,
    update_release: Option<voice_core::update::Release>,
    update_before_check: UpdateView,
    update_checking: bool,
    update_ready: Option<std::path::PathBuf>,
    update_waiting_logged: bool,
}

impl Controller {
    pub fn new(notifier: Notifier) -> Controller {
        voice_core::paths::ensure_dirs();
        let settings = Settings::load();
        i18n::set_lang(Lang::from_id(&settings.ui_language));
        let sounds = Sounds::new(&settings.sound_set, settings.sound_volume);
        let mut bar = BarView::new();
        bar.set_style(&settings.style);
        bar.set_place(&settings.bar_position);
        bar.set_titles();
        Controller {
            notifier,
            phase: Phase::Idle,
            sounds,
            bar,
            panel: PanelModel::default(),
            prefs: SettingsModel::default(),
            settings_open: false,
            onboarding: OnboardingModel::default(),
            onboarding_open: false,
            settings,
            store: HistoryStore::default(),
            retrying: HashSet::new(),
            copied_at: None,
            shell: Vec::new(),
            panel_open: false,
            panel_closed_at: -10.0,
            recorder: Recorder::default(),
            current: None,
            live: None,
            saved_clipboard: None,
            restore_pending: false,
            rec_start_mono: 0.0,
            last_warm: 0.0,
            last_good_key: None,
            key_status: HashMap::new(),
            online: true,
            timers: Vec::new(),
            started: Instant::now(),
            preview_until: None,
            preview_transcribing: false,
            update: UpdateView::Unknown,
            update_release: None,
            update_before_check: UpdateView::Unknown,
            update_checking: false,
            update_ready: None,
            update_waiting_logged: false,
        }
    }

    fn trigger(&self) -> TriggerKey {
        TriggerKey::by_id(&self.settings.trigger)
    }

    fn after(&mut self, secs: f64, t: Timer) {
        self.timers.push((Instant::now() + Duration::from_secs_f64(secs.max(0.0)), t));
    }

    fn cancel_timer(&mut self, f: impl Fn(&Timer) -> bool) {
        self.timers.retain(|(_, t)| !f(t));
    }

    /// Найближча відкладена справа (для циклу подій).
    pub fn next_timer(&self) -> Option<Instant> {
        self.timers.iter().map(|(t, _)| *t).min()
    }

    /// Старт програми.
    pub fn launch(&mut self) {
        voice_core::paths::ensure_dirs();
        self.last_good_key = voice_core::history::last_good_key_tail();
        self.store.load();
        vlog!(
            "старт: pid {}; мікрофон: {}; клавіша: {}",
            std::process::id(),
            if platform::mic_allowed() { "дозволено" } else { "заборонено" },
            self.trigger().title
        );
        self.recover_interrupted();
        self.auto_cleanup();
        // рівень і спектр із потоку звуку — у головний
        let n = self.notifier.clone();
        self.recorder.on_level = Some(Arc::new(Box::new(move |v, t, b| n.send(UserEvent::Level(v, t, b)))));
        let spectrum = Mutex::new(logic::Spectrum::default());
        if let Ok(mut a) = self.recorder.analyzer.lock() {
            *a = Some(Box::new(move |c: &[i16]| spectrum.lock().map(|mut s| s.levels(c)).unwrap_or_default()));
        }
        platform::set_trigger(&self.settings.trigger);
        let n = self.notifier.clone();
        if platform::install_keys(Box::new(move |a| n.send(UserEvent::Key(a)))) {
            vlog!("клавіші увімкнено: двічі {} — почати, раз — зупинити, Esc — скасувати", self.trigger().title);
        } else {
            vlog!("перехоплювач клавіш не встановився");
        }
        self.after(4.0, Timer::RetryPending);
        self.after(20.0, Timer::OnlineCheck);
        self.update_launch();
        // ключа ще немає — вікно першого запуску (без ключа Voice нічого не вміє)
        if load_keys().is_empty() {
            vlog!("ключа AssemblyAI немає — показую вікно першого запуску");
            self.open_onboarding();
        }
        self.refresh();
    }

    // MARK: - Стан

    /// Панель бачить стан через свою модель.
    pub fn refresh(&mut self) {
        let m = &mut self.panel;
        m.phase = self.phase;
        m.rec_start = self.rec_start_mono;
        m.mic_ok = platform::mic_allowed();
        m.hotkey_ok = platform::keys_installed();
        m.trigger = Some(TriggerKey::by_id(&self.settings.trigger));
        m.credit = self.settings.credit.clone();
        let all_keys = load_keys();
        m.key_tail = all_keys.first().map(|k| key_tail(k));
        if self.copied_at.is_some_and(|t| t.elapsed() > Duration::from_millis(1500)) {
            m.copied_id = None;
            self.copied_at = None;
        }
        let p = &mut self.prefs;
        p.keys = all_keys
            .iter()
            .map(|k| KeyRow { tail: key_tail(k), status: self.key_status.get(k).copied().unwrap_or_default() })
            .collect();
        p.language = self.settings.language.clone();
        p.ui_language = self.settings.ui_language.clone();
        p.trigger = TriggerKey::by_id(&self.settings.trigger);
        p.style = BarStyle::by_id(&self.settings.style);
        p.place = BarPlace::parse(&self.settings.bar_position).unwrap_or_default();
        p.audio_limit_mb = self.settings.audio_limit_mb;
        p.update = self.update.clone();
        self.panel.update = self.update.clone();
        self.shell.push(ShellCmd::TrayIcon(self.phase));
    }

    // MARK: - Події

    pub fn handle(&mut self, e: UserEvent) {
        match e {
            UserEvent::Key(a) => self.key(a),
            UserEvent::Level(v, t, b) => {
                if self.phase == Phase::Recording {
                    self.bar.level(voice_core_level(v), t, &b);
                }
            }
            UserEvent::Recognized { id, out, t0, audio_s, retry } => match retry {
                None => self.finish(id, *out, t0, audio_s),
                Some(auto) => self.retry_done(id, *out, t0, auto),
            },
            UserEvent::Delivered { pasted, seq, job } => self.delivered(pasted, seq, job),
            UserEvent::KeyChecked(key, ok) => self.key_checked(&key, ok),
            UserEvent::OnboardingChecked(key, ok) => self.onboarding_checked(key, ok),
            UserEvent::Online(ok) => {
                let was = self.online;
                self.online = ok;
                if ok && !was {
                    vlog!("інтернет повернувся — пробую невдалі записи");
                    self.after(2.0, Timer::RetryPending);
                }
            }
            UserEvent::UpdateChecked { result, manual } => self.update_checked(result, manual),
            UserEvent::UpdateProgress(p) => self.update_progress(p),
            UserEvent::UpdateDownloaded(r) => self.update_downloaded(r),
            UserEvent::Tray(_) | UserEvent::Menu(_) | UserEvent::Wake => {}
        }
    }

    /// Відкладені справи, час яких настав.
    pub fn run_timers(&mut self) {
        let now = Instant::now();
        let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.timers).into_iter().partition(|(t, _)| *t <= now);
        self.timers = rest;
        for (_, t) in due {
            match t {
                Timer::RecTick => self.recording_tick(),
                Timer::RestoreClipboard(seq) => {
                    self.restore_pending = false;
                    if let Some(s) = self.saved_clipboard.take() {
                        platform::clipboard_restore(s, seq);
                    }
                }
                Timer::RetryPending => self.retry_pending(),
                Timer::OnlineCheck => {
                    let n = self.notifier.clone();
                    std::thread::spawn(move || n.send(UserEvent::Online(reachable())));
                    self.after(20.0, Timer::OnlineCheck);
                }
                Timer::ClosePanel => self.shell.push(ShellCmd::ClosePanel),
                Timer::UpdateCheck => self.update_timer(),
                Timer::UpdateInstall => self.install_when_idle(),
            }
        }
    }

    fn key(&mut self, a: KeyAction) {
        match a {
            KeyAction::Start => {
                if self.onboarding_open {
                    // ключ ще не перевірено — диктувати нічим
                    self.bar.show(BarState::message("key.fill", BarTint::Warning, t("Спершу встав ключ AssemblyAI"), None), Some(2.5));
                } else if self.phase == Phase::Idle {
                    self.start_recording();
                }
            }
            KeyAction::Stop => {
                if self.phase == Phase::Recording {
                    self.stop_recording();
                }
            }
            KeyAction::Cancel => self.cancel_recording(),
            KeyAction::PasteLast => self.paste_last(),
            KeyAction::CopyLast => self.copy_last(),
            KeyAction::History => self.shell.push(ShellCmd::OpenHistory),
        }
    }

    // MARK: - Запис

    fn start_recording(&mut self) {
        self.shell.push(ShellCmd::ClosePanel); // клавіатура — назад програмі, куди піде текст
        if !platform::mic_allowed() {
            vlog!("запис не почато: мікрофон заборонено");
            self.sounds.play(Cue::Error);
            self.bar.show(BarState::message("mic.slash.fill", BarTint::Warning, t("Немає доступу до мікрофона"), None), Some(3.0));
            self.refresh();
            return;
        }
        let keys = load_keys();
        if keys.is_empty() {
            vlog!("запис не почато: немає ключа AssemblyAI");
            self.sounds.play(Cue::Error);
            self.bar.show(
                BarState::message("key.fill", BarTint::Warning, t("Немає ключа AssemblyAI"), Some(t("встав його в налаштуваннях"))),
                Some(3.5),
            );
            self.refresh();
            return;
        }
        let started = now();
        let mut id = file_stamp(&started);
        if self.store.entry(&id).is_some() {
            id = format!("{id}-{}", fastrand::u32(100..1000));
        }
        let file = voice_core::paths::audio_dir().join(format!("{id}.wav"));
        self.sounds.play(Cue::Start);
        // Dictation (звук на сервер уже під час запису) знає російську й англійську, але не українську —
        // українська йде файлом після «стоп»
        let lang = self.settings.language.clone();
        let live = dictation_language(&lang)
            .then(|| Arc::new(LiveDictation::start(&keys[start_index(&keys, self.last_good_key.as_deref())], &lang)));
        if let Some(l) = &live {
            let l2 = l.clone();
            self.recorder.set_chunk_sink(Some(Box::new(move |b: &[u8]| l2.feed(b))));
        }
        if let Err(e) = self.recorder.start(&file) {
            self.recorder.set_chunk_sink(None);
            if let Some(l) = &live {
                l.cancel();
            }
            vlog!("помилка мікрофона: {e}");
            let _ = std::fs::remove_file(&file);
            self.sounds.play(Cue::Error);
            self.bar.show(BarState::message("mic.slash.fill", BarTint::Warning, t("Мікрофон не запустився"), None), Some(3.0));
            return;
        }
        self.live = live;
        self.phase = Phase::Recording;
        platform::set_recording(true);
        self.current = Some(id.clone());
        self.rec_start_mono = mono_now();
        let mut e = Entry::new(id, started, EntryStatus::Recording);
        e.audio_file = Some(file.display().to_string());
        e.cost_usd = Some(0.0);
        if let Some((name, path)) = platform::frontmost_app() {
            e.app_name = Some(name);
            e.app_bundle = Some(path);
        }
        self.store.put(e);
        vlog!("стан: recording");
        self.bar.begin_recording();
        self.bar.show(BarState::Recording, None);
        aai::warm_connection();
        self.last_warm = mono_now();
        self.after(0.25, Timer::RecTick);
        self.refresh();
    }

    fn recording_tick(&mut self) {
        if self.phase != Phase::Recording {
            return;
        }
        if mono_now() - self.rec_start_mono >= MAX_RECORDING_SECONDS {
            vlog!("10 хвилин — зупиняю запис сам");
            self.stop_recording();
            return;
        }
        if mono_now() - self.last_warm >= WARM_EVERY_SECONDS {
            aai::warm_connection();
            self.last_warm = mono_now();
        }
        self.after(0.25, Timer::RecTick);
    }

    pub fn stop_recording(&mut self) {
        let Some(id) = self.current.clone() else { return };
        if self.phase != Phase::Recording {
            return;
        }
        let t0 = mono_now();
        self.cancel_timer(|t| *t == Timer::RecTick);
        let samples = self.recorder.stop();
        let live = self.live.take();
        platform::set_recording(false);
        let audio_s = samples.len() as f64 / WAV_RATE as f64;
        if audio_s < MIN_RECORDING_SECONDS {
            if let Some(l) = live {
                l.cancel();
            }
            self.phase = Phase::Idle;
            self.current = None;
            self.discard(&id);
            self.sounds.play(Cue::Cancel);
            self.bar.hide();
            vlog!("стан: idle — запис коротший за 0,3 с, відкинуто");
            self.refresh();
            return;
        }
        // тиша (звук старту на початку не рахується) — не відправляємо, нічого не вставляємо
        let vad = VoiceActivity::new(&samples, self.sounds.chime_guard());
        let voiced = vad.voiced(0.0, f64::INFINITY);
        if voiced < 0.25 {
            if let Some(l) = live {
                l.cancel();
            }
            self.phase = Phase::Idle;
            self.current = None;
            self.store.update(&id, |e| {
                e.status = EntryStatus::Empty;
                e.audio_s = audio_s;
                e.text = Some(String::new());
                e.error = None;
            });
            self.sounds.play(Cue::Cancel);
            self.bar.show(BarState::message("ear", BarTint::Neutral, t("Нічого не почув"), None), Some(1.6));
            vlog!("стан: idle — тиша ({} с запису, голосу {} с), не відправляю", ua1(audio_s), ua1(voiced));
            self.auto_cleanup();
            self.refresh();
            return;
        }
        self.sounds.play(Cue::Stop);
        self.phase = Phase::Transcribing;
        self.store.update(&id, |e| {
            e.status = EntryStatus::Transcribing;
            e.audio_s = audio_s;
        });
        vlog!("стан: transcribing ({} с звуку)", ua1(audio_s));
        self.bar.show(BarState::Transcribing, None);
        self.refresh();
        let wav = make_wav(&samples);
        self.recognize(id, wav, audio_s, live, t0, None);
    }

    /// Dictation: те, що пішло під час запису, а якщо ні (довший за 2 хв, збій) — цілим файлом.
    /// Не вдалося й так — файлом через /v2/transcript (там і перебір ключів).
    fn recognize(&mut self, id: String, wav: Vec<u8>, audio_s: f64, live: Option<Arc<LiveDictation>>, t0: f64, retry: Option<bool>) {
        let keys = load_keys();
        let start = start_index(&keys, self.last_good_key.as_deref());
        let lang = self.settings.language.clone();
        let n = self.notifier.clone();
        std::thread::spawn(move || {
            let send = |out: Outcome| n.send(UserEvent::Recognized { id: id.clone(), out: Box::new(out), t0, audio_s, retry });
            let terms = logic::vocabulary_terms(&logic::dictionary_text());
            // українська (і коли ключів немає) — одразу файлом: Dictation її не знає
            if keys.is_empty() || !dictation_language(&lang) {
                return send(aai::transcribe(&wav, &keys, start, &terms, &lang, &|s| vlog!("{s}")));
            }
            let key = live.as_ref().map(|l| l.key.clone()).unwrap_or_else(|| keys[start].clone());
            let got = |text: String| Outcome {
                text: Some(logic::tidy_text(&text)),
                key_tail: Some(key_tail(&key)),
                engine: Engine::Dictation,
                ..Outcome::default()
            };
            if let Some(l) = &live {
                match l.finish(6.0) {
                    Ok(t) => return send(got(t)),
                    Err(why) => vlog!("Dictation під час запису: {why} — шлю цілим файлом"),
                }
            }
            match dictate(&wav, &key, &lang, logic::dictation_deadline(audio_s)) {
                Ok(t) => send(got(t)),
                Err(why) => {
                    vlog!("Dictation: {why} — розпізнаю файлом");
                    send(aai::transcribe(&wav, &keys, start, &terms, &lang, &|s| vlog!("{s}")))
                }
            }
        });
    }

    pub fn cancel_recording(&mut self) {
        let Some(id) = self.current.clone() else { return };
        if self.phase != Phase::Recording {
            return;
        }
        self.cancel_timer(|t| *t == Timer::RecTick);
        let samples = self.recorder.stop();
        if let Some(l) = self.live.take() {
            l.cancel();
        }
        platform::set_recording(false);
        self.phase = Phase::Idle;
        self.current = None;
        let audio_s = samples.len() as f64 / WAV_RATE as f64;
        let kept = audio_s >= MIN_RECORDING_SECONDS;
        if kept {
            self.store.update(&id, |e| {
                e.status = EntryStatus::Cancelled;
                e.audio_s = audio_s;
            });
        } else {
            self.discard(&id);
        }
        self.sounds.play(Cue::Cancel);
        self.bar.show(
            BarState::message("xmark", BarTint::Neutral, t("Скасовано"), if kept { Some(t("запис в історії")) } else { None }),
            Some(1.1),
        );
        vlog!("стан: idle — запис скасовано");
        self.auto_cleanup();
        self.refresh();
    }

    fn discard(&mut self, id: &str) {
        if let Some(f) = self.store.entry(id).and_then(|e| e.audio_file.clone()) {
            let _ = std::fs::remove_file(f);
        }
        self.store.update(id, |e| {
            e.status = EntryStatus::Discarded;
            e.audio_file = None;
        });
    }

    // MARK: - Результат

    fn finish(&mut self, id: String, out: Outcome, t0: f64, audio_s: f64) {
        self.current = None;
        let total = ms_since(t0);
        let engine = out.engine;
        // AssemblyAI рахує лише розпізнане
        let file_cost = if out.text.is_some() { engine.cost(audio_s) } else { 0.0 };
        let Some(raw) = out.text.clone() else {
            let f = out.failure.clone().unwrap_or(Failure::Failed("невідомо".into()));
            self.phase = Phase::Idle;
            self.sounds.play(Cue::Error);
            self.bar.show(
                BarState::message("exclamationmark.triangle.fill", BarTint::Warning, t(f.reason()), Some(t("запис збережено"))),
                Some(3.5),
            );
            vlog!("стан: idle — помилка: {} ({})", f.reason(), f.detail());
            self.store.update(&id, |e| {
                e.status = EntryStatus::Failed;
                e.error = Some(f.reason().into());
                e.retryable = f.retryable();
                e.total_ms = Some(total);
                e.key_tail = out.key_tail.clone();
                e.transcript_id = out.transcript_id.clone();
                e.engine = Some(engine.as_str().into());
            });
            self.auto_cleanup();
            self.refresh();
            return;
        };
        if let Some(k) = &out.key_tail {
            self.last_good_key = Some(k.clone());
        }
        let vad = self.vad_for(&id, self.sounds.chime_guard());
        let (cleaned, removed) = logic::clean_hallucinations(&raw, &out.words, vad.as_ref());
        if removed > 0 {
            vlog!("прибрано вигадане на тиші: {removed} слів");
        }
        let text = logic::vocabulary_apply(&logic::dictionary_text(), &cleaned);
        if text.is_empty() {
            self.phase = Phase::Idle;
            self.sounds.play(Cue::Cancel);
            self.bar.show(BarState::message("ear", BarTint::Neutral, t("Нічого не почув"), None), Some(2.0));
            self.store.update(&id, |e| {
                e.status = EntryStatus::Empty;
                e.text = Some(String::new());
                e.error = None;
                e.total_ms = Some(total);
                e.key_tail = out.key_tail.clone();
                e.transcript_id = out.transcript_id.clone();
                e.engine = Some(engine.as_str().into());
                e.cost_usd = Some(e.cost_usd.unwrap_or(0.0) + file_cost);
            });
            vlog!("стан: idle — порожній текст ({} с звуку, {total} мс, {})", ua1(audio_s), engine.title());
            self.auto_cleanup();
            self.refresh();
            return;
        }
        let job = Deliver::Dictation { id, text: text.clone(), total_ms: total, out: Box::new(out), file_cost };
        self.deliver(&text, job, false);
    }

    /// Голос у записі (для захисту від вигаданого на тиші) — із файлу диктовки.
    fn vad_for(&self, id: &str, ignore_first: f64) -> Option<VoiceActivity> {
        let f = self.store.entry(id)?.audio_file.clone()?;
        let d = std::fs::read(f).ok()?;
        Some(VoiceActivity::new(&wav_samples(&d)?, ignore_first))
    }

    /// Текст + пробіл у буфер, далі — Ctrl+V, щойно відпущено всі модифікатори. Вставилось — буфер за мить
    /// повертається до того, що там було; не вставилось — текст лишається в буфері, щоб вставити руками.
    /// `from_panel` — вставка кнопкою з панелі: спершу повернути наперед програму, що була під панеллю.
    fn deliver(&mut self, text: &str, job: Deliver, from_panel: bool) {
        // попередня вставка ще не повернула буфер: у ньому її текст, а справжній вміст уже збережено
        if !self.restore_pending {
            self.saved_clipboard = Some(platform::clipboard_snapshot());
        }
        self.cancel_timer(|t| matches!(t, Timer::RestoreClipboard(_)));
        self.restore_pending = false;
        let seq = platform::clipboard_set_text(&format!("{text} "));
        let n = self.notifier.clone();
        if !platform::keys_installed() {
            n.send(UserEvent::Delivered { pasted: false, seq, job });
            return;
        }
        if self.panel_open {
            self.shell.push(ShellCmd::ClosePanel);
        }
        let restore = from_panel;
        let wait = (0.15 - (mono_now() - self.panel_closed_at)).max(if from_panel { 0.15 } else { 0.0 });
        std::thread::spawn(move || {
            if restore {
                platform::restore_last_app();
            }
            std::thread::sleep(Duration::from_secs_f64(wait));
            // попереду вікно самого Voice — вставляти нікуди, текст лишається в буфері
            if platform::frontmost_is_self() {
                return n.send(UserEvent::Delivered { pasted: false, seq, job });
            }
            // чекаємо (до 2,5 с), поки відпущено Ctrl/Alt/Shift/Win, щоб Ctrl+V не злився з пальцями на клавішах
            let t = Instant::now();
            while platform::modifiers_held() {
                if t.elapsed() > Duration::from_millis(2500) {
                    return n.send(UserEvent::Delivered { pasted: false, seq, job });
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            std::thread::sleep(Duration::from_millis(50));
            platform::send_paste();
            n.send(UserEvent::Delivered { pasted: true, seq, job });
        });
    }

    fn delivered(&mut self, pasted: bool, seq: u32, job: Deliver) {
        if pasted {
            // повернути старий вміст через секунду (раніше не можна: повільна програма читає буфер не одразу)
            self.restore_pending = true;
            // деякі програми Windows читають буфер не одразу — повертаємо старий вміст трохи пізніше, ніж на Mac
            self.after(if cfg!(windows) { 1.5 } else { 1.0 }, Timer::RestoreClipboard(seq));
        } else {
            self.saved_clipboard = None;
        }
        match job {
            Deliver::Again => {
                if !pasted && self.phase == Phase::Idle {
                    self.bar.show(
                        BarState::message("doc.on.clipboard", BarTint::Accent, t("Текст у буфері"), Some(t("встав Ctrl+V"))),
                        Some(2.5),
                    );
                }
            }
            Deliver::Dictation { id, text, total_ms, out, file_cost } => {
                self.phase = Phase::Idle;
                if pasted {
                    self.bar.show(BarState::Done(i18n::words(text.split_whitespace().count() as i64)), Some(1.3));
                } else {
                    self.bar.show(
                        BarState::message("doc.on.clipboard", BarTint::Accent, t("Текст у буфері"), Some(t("встав Ctrl+V"))),
                        Some(3.0),
                    );
                }
                let front = if pasted { platform::frontmost_app() } else { None };
                let engine = out.engine;
                self.store.update(&id, |e| {
                    e.status = if pasted { EntryStatus::Pasted } else { EntryStatus::Copied };
                    e.text = Some(text.clone());
                    e.error = None;
                    e.total_ms = Some(total_ms);
                    e.key_tail = out.key_tail.clone();
                    e.transcript_id = out.transcript_id.clone();
                    e.engine = Some(engine.as_str().into());
                    e.cost_usd = Some(e.cost_usd.unwrap_or(0.0) + file_cost);
                    if let Some((name, path)) = front {
                        e.app_name = Some(name);
                        e.app_bundle = Some(path);
                    }
                });
                vlog!(
                    "стан: idle — {} ({total_ms} мс, {}, ключ …{})",
                    if pasted { "вставлено" } else { "лише в буфері" },
                    engine.title(),
                    out.key_tail.as_deref().unwrap_or("?")
                );
                self.auto_cleanup();
                self.refresh();
            }
        }
    }

    // MARK: - Останнє, копіювання

    fn paste_last(&mut self) {
        let Some(text) = self.store.last_with_text().and_then(|e| e.text.clone()) else {
            if self.phase == Phase::Idle {
                self.bar.show(BarState::message("tray", BarTint::Neutral, t("Історія ще порожня"), None), Some(1.5));
            }
            return;
        };
        self.deliver(&text, Deliver::Again, false);
    }

    fn copy_last(&mut self) {
        let Some(e) = self.store.last_with_text().cloned() else {
            if self.phase == Phase::Idle {
                self.bar.show(BarState::message("tray", BarTint::Neutral, t("Історія ще порожня"), None), Some(1.5));
            }
            return;
        };
        self.copy(&e);
        if self.phase == Phase::Idle {
            let s = voice_core::text::snippet(e.text.as_deref(), 26);
            self.bar.show(BarState::message("checkmark", BarTint::Accent, t("Скопійовано"), Some(&s)), Some(1.5));
        }
    }

    pub fn copy(&mut self, e: &Entry) {
        if let Some(t) = e.text.as_deref().filter(|t| !t.is_empty()) {
            platform::copy_text(t);
        }
    }

    // MARK: - Повтор невдалих

    pub fn retry(&mut self, id: &str, auto: bool) {
        let Some(e) = self.store.entry(id).cloned() else { return };
        if e.busy() || self.retrying.contains(id) {
            return;
        }
        let Some(f) = e.audio_file.clone() else { return };
        let Ok(wav) = std::fs::read(&f) else { return };
        self.retrying.insert(id.to_string());
        self.store.update(id, |e| e.attempts += 1);
        vlog!("повтор ({}): {id}", if auto { "сам" } else { "вручну" });
        self.recognize(id.to_string(), wav, e.audio_s, None, mono_now(), Some(auto));
    }

    fn retry_done(&mut self, id: String, out: Outcome, t0: f64, auto: bool) {
        self.retrying.remove(&id);
        let Some(raw) = out.text.clone() else {
            let f = out.failure.clone().unwrap_or(Failure::Failed("невідомо".into()));
            self.store.update(&id, |e| {
                if !matches!(e.status, EntryStatus::Pasted | EntryStatus::Copied | EntryStatus::Ready) {
                    e.status = EntryStatus::Failed;
                    e.error = Some(f.reason().into());
                    e.retryable = f.retryable();
                }
            });
            vlog!("повтор не вдався: {} ({})", f.reason(), f.detail());
            if !auto {
                self.sounds.play(Cue::Error);
            }
            self.auto_cleanup();
            self.refresh();
            return;
        };
        if let Some(k) = &out.key_tail {
            self.last_good_key = Some(k.clone());
        }
        let vad = self.vad_for(&id, 0.45);
        let (cleaned, removed) = logic::clean_hallucinations(&raw, &out.words, vad.as_ref());
        if removed > 0 {
            vlog!("прибрано вигадане на тиші: {removed} слів");
        }
        let text = logic::vocabulary_apply(&logic::dictionary_text(), &cleaned);
        let audio_s = self.store.entry(&id).map(|e| e.audio_s).unwrap_or(0.0);
        self.store.update(&id, |e| {
            if text.is_empty() {
                if e.status != EntryStatus::Pasted {
                    e.status = EntryStatus::Empty;
                }
            } else if e.status != EntryStatus::Pasted {
                e.status = if auto { EntryStatus::Ready } else { EntryStatus::Copied };
            }
            e.text = Some(text.clone());
            e.error = None;
            e.retryable = false;
            e.total_ms = Some(ms_since(t0));
            e.key_tail = out.key_tail.clone();
            e.transcript_id = out.transcript_id.clone();
            e.engine = Some(out.engine.as_str().into());
            e.cost_usd = Some(e.cost_usd.unwrap_or(0.0) + out.engine.cost(audio_s));
        });
        vlog!("повтор вдався: {id} ({})", if text.is_empty() { "тиша".to_string() } else { format!("{} слів", text.split_whitespace().count()) });
        if !text.is_empty() {
            if let Some(fresh) = self.store.entry(&id).cloned() {
                if !auto {
                    self.copy(&fresh);
                } else if self.phase == Phase::Idle {
                    self.bar.show(
                        BarState::message("arrow.clockwise", BarTint::Success, t("Розпізнав збережений запис"), Some(t("він в історії"))),
                        Some(2.5),
                    );
                }
            }
        }
        self.auto_cleanup();
        self.refresh();
    }

    /// Невдалі через зв'язок/сервер за останню добу — ще раз, сам (до 3 спроб).
    fn retry_pending(&mut self) {
        if !self.online {
            return;
        }
        let day_ago = now() - chrono::Duration::days(1);
        let ids: Vec<String> = self
            .store
            .entries
            .iter()
            .filter(|e| e.status == EntryStatus::Failed && e.retryable && e.attempts < AUTO_RETRY_LIMIT && e.ts > day_ago)
            .map(|e| e.id.clone())
            .collect();
        for id in ids {
            self.retry(&id, true);
        }
    }

    // MARK: - Старт: полагодити обірване, прибрати старий звук

    fn recover_interrupted(&mut self) {
        let busy: Vec<Entry> = self.store.entries.iter().filter(|e| e.busy()).cloned().collect();
        for e in busy {
            let mut secs = e.audio_s;
            match e.audio_file.as_deref().map(std::path::Path::new) {
                Some(f) if f.exists() => {
                    if e.status == EntryStatus::Recording {
                        secs = repair_wav(f).unwrap_or(0.0);
                    }
                }
                _ => secs = 0.0,
            }
            if secs < MIN_RECORDING_SECONDS {
                self.discard(&e.id);
                continue;
            }
            // причина зберігається українською (як на Mac), показується перекладеною
            let why = if e.status == EntryStatus::Recording {
                "Перервано: Voice закрився посеред запису"
            } else {
                "Перервано: Voice закрився посеред розпізнавання"
            };
            self.store.update(&e.id, |x| {
                x.status = EntryStatus::Failed;
                x.audio_s = secs;
                x.error = Some(why.into());
                x.retryable = true;
            });
            vlog!("відновлено обірвану диктовку {} ({} с звуку)", e.id, ua1(secs));
        }
    }

    /// Звуку більше за ліміт — видалити найстаріший (до 80 % ліміту), крім диктовки, що записується,
    /// розпізнається чи повторюється. Після кожної диктовки, на старті й коли ліміт зменшили.
    fn auto_cleanup(&mut self) {
        let limit = self.settings.audio_limit_mb;
        if limit == 0 {
            return;
        }
        let mut busy = self.retrying.clone();
        busy.extend(self.current.clone());
        if let Some(r) = voice_core::cleanup::auto_cleanup(&mut self.store, limit, &busy) {
            if r.files > 0 {
                vlog!(
                    "автоочищення: видалено {} {} ({}), лишилось {}",
                    r.files,
                    ua_plural(r.files as i64, "запис", "записи", "записів"),
                    file_size(r.bytes),
                    file_size(r.left)
                );
            }
            if self.settings_open {
                self.update_audio_usage();
            }
        }
    }

    // MARK: - Панель

    pub fn panel_action(&mut self, a: Action) {
        match a {
            Action::Copy(id) => {
                if let Some(e) = self.store.entry(&id).cloned() {
                    self.copy(&e);
                    self.panel.copied_id = Some(id);
                    self.copied_at = Some(Instant::now());
                    self.after(0.65, Timer::ClosePanel);
                }
            }
            Action::Paste(id) => {
                if let Some(t) = self.store.entry(&id).and_then(|e| e.text.clone()).filter(|t| !t.is_empty()) {
                    self.shell.push(ShellCmd::ClosePanel);
                    self.deliver(&t, Deliver::Again, true);
                }
            }
            Action::Retry(id) => self.retry(&id, false),
            Action::OpenHistory(id) => {
                self.shell.push(ShellCmd::ClosePanel);
                self.shell.push(ShellCmd::ShowHistory(id));
            }
            Action::OpenSettings => {
                self.shell.push(ShellCmd::ClosePanel);
                self.shell.push(ShellCmd::OpenSettings(None));
            }
            Action::EditKey => {
                self.shell.push(ShellCmd::ClosePanel);
                self.prefs.focus_key = true;
                self.shell.push(ShellCmd::OpenSettings(Some(Section::Dictation)));
            }
            Action::OpenDashboard => {
                self.shell.push(ShellCmd::ClosePanel);
                platform::open_url("https://www.assemblyai.com/dashboard/home");
            }
            Action::SaveCredit(v) => {
                self.settings.credit = Some(CreditCheck { usd: v, at: now() });
                self.settings.save();
                vlog!("залишок звірено з кабінетом: {}", voice_core::text::usd(v));
                self.panel.page = Page::Stats;
            }
            Action::OpenPermissions => {
                self.shell.push(ShellCmd::ClosePanel);
                platform::open_mic_settings();
            }
            Action::GetKey => platform::open_url(onboarding::API_KEYS_URL),
            Action::Update => self.start_update(),
            Action::UpdatePage => {
                self.shell.push(ShellCmd::ClosePanel);
                self.open_release_page();
            }
            Action::Stop => {
                self.shell.push(ShellCmd::ClosePanel);
                self.stop_recording();
            }
            Action::Cancel => {
                self.cancel_recording();
                self.shell.push(ShellCmd::ClosePanel);
            }
            Action::Quit => self.shell.push(ShellCmd::Quit),
        }
        self.refresh();
    }

    // MARK: - Вікно «Налаштування»

    /// Перед показом вікна: свіжі дані (автозапуск, словник, місце, звуки), без підтверджень;
    /// ключів немає — поле для ключа (з буфера, якщо там ключ) і курсор у ньому.
    pub fn prepare_settings(&mut self, section: Option<Section>) {
        if let Some(s) = section {
            self.prefs.section = s;
        }
        self.refresh();
        self.prefs.reset_transient();
        self.prefs.key_offline = false;
        self.prefs.login = platform::launch_at_login();
        self.prefs.vocabulary_size = logic::vocabulary_terms(&logic::dictionary_text()).len();
        self.prefs.sounds = SoundsState::new(&self.settings.sound_set, self.settings.sound_volume);
        self.update_audio_usage();
        if load_keys().is_empty() {
            self.prefs.key_edit = Some(KeyEdit::Add);
            self.key_from_clipboard();
            if self.prefs.section == Section::Dictation {
                self.prefs.focus_key = true;
            }
        }
        self.refresh();
    }

    /// У буфері ключ AssemblyAI, якого ще немає в списку, — одразу в поле.
    fn key_from_clipboard(&mut self) {
        if !self.prefs.key_input.is_empty() {
            return;
        }
        let clip = platform::clipboard_text().unwrap_or_default().trim().to_string();
        if looks_like_key(&clip) && !load_keys().contains(&clip) {
            self.prefs.key_input = clip;
        }
    }

    pub fn settings_action(&mut self, a: SettingsAction) {
        match a {
            SettingsAction::EditKey(e) => {
                self.prefs.key_edit = Some(e);
                self.prefs.key_delete = None;
                self.prefs.key_input.clear();
                self.key_from_clipboard();
                self.prefs.focus_key = true;
            }
            SettingsAction::SaveKey(e, key) => self.save_key(e, key),
            SettingsAction::DeleteKey(i) => self.delete_key(i),
            SettingsAction::GetKey => platform::open_url(onboarding::API_KEYS_URL),
            SettingsAction::SetLanguage(l) => {
                if l != self.settings.language && LANGUAGES.contains(&l) {
                    self.settings.language = l.into();
                    self.settings.save();
                    vlog!("мова диктовки: {l}");
                }
            }
            SettingsAction::SetTrigger(id) => {
                if id != self.settings.trigger {
                    self.settings.trigger = id.into();
                    self.settings.save();
                    platform::set_trigger(id);
                    vlog!("клавіша: двічі {}", self.trigger().title);
                }
            }
            SettingsAction::OpenVocabulary => {
                logic::ensure_vocabulary_file();
                platform::open_path(&voice_core::paths::vocabulary_path().display().to_string());
            }
            SettingsAction::SetUiLanguage(l) => {
                if l != self.settings.ui_language && LANGUAGES.contains(&l) {
                    self.settings.ui_language = l.into();
                    self.settings.save();
                    i18n::set_lang(Lang::from_id(l));
                    self.bar.set_titles();
                    self.shell.push(ShellCmd::LanguageChanged);
                    vlog!("мова інтерфейсу: {l}");
                }
            }
            SettingsAction::SetStyle(s) => {
                if s.id() != self.settings.style {
                    self.settings.style = s.id().into();
                    self.settings.save();
                    self.bar.set_style(s.id());
                    vlog!("вигляд смужки: {}", s.title());
                }
                self.preview_bar();
            }
            SettingsAction::SetPlace(p) => {
                if p.as_str() != self.settings.bar_position {
                    self.settings.bar_position = p.as_str().into();
                    self.settings.save();
                    if self.phase == Phase::Idle {
                        self.bar.hide_now(); // показ почнеться наново вже на новому місці
                    }
                    self.bar.set_place(p.as_str());
                    vlog!("місце смужки: {}", p.as_str());
                }
                self.preview_bar();
            }
            SettingsAction::Sound(a) => self.sound_action(a),
            SettingsAction::SetAudioLimit(mb) => {
                let old = self.settings.audio_limit_mb;
                if mb != old {
                    self.settings.audio_limit_mb = mb;
                    self.settings.save();
                    vlog!("ліміт записів: {}", if mb == 0 { "без обмежень".to_string() } else { format!("{mb} МБ") });
                    // зменшили — почистити одразу
                    if mb != 0 && (old == 0 || mb < old) {
                        self.auto_cleanup();
                    }
                    self.update_audio_usage();
                }
            }
            SettingsAction::DeleteAudio => self.delete_audio(),
            SettingsAction::SetLaunchAtLogin(on) => {
                if let Err(e) = platform::set_launch_at_login(on) {
                    vlog!("автозапуск: {e}");
                }
                self.prefs.login = platform::launch_at_login();
                vlog!("автозапуск: {}", if on { "увімкнено" } else { "вимкнено" });
            }
            SettingsAction::Uninstall => self.uninstall(),
            SettingsAction::Update => self.start_update(),
            SettingsAction::UpdatePage => self.open_release_page(),
            SettingsAction::CheckUpdates => self.check_updates(true),
        }
        self.refresh();
    }

    /// Звуки: послухати, обрати набір, гучність.
    fn sound_action(&mut self, a: SoundsAction) {
        match a {
            SoundsAction::Audition(set, cue) => {
                let secs = self.sounds.audition(set, cue);
                if secs > 0.0 {
                    self.prefs.sounds.sounding(set, cue, secs);
                }
            }
            SoundsAction::Choose(set) => {
                if set != self.settings.sound_set {
                    self.settings.sound_set = set.into();
                    self.settings.save();
                    self.sounds.use_set(set);
                    vlog!("звуки: {}", crate::model::sound_set(set).title);
                }
            }
            SoundsAction::Volume(v) => self.sounds.volume = v,
            SoundsAction::VolumeEnd => {
                self.settings.sound_volume = self.sounds.volume;
                self.settings.save();
            }
        }
    }

    // MARK: - Перший запуск

    fn open_onboarding(&mut self) {
        let clip = platform::clipboard_text().unwrap_or_default().trim().to_string();
        if looks_like_key(&clip) && self.onboarding.key_input.is_empty() {
            self.onboarding.key_input = clip;
        }
        self.onboarding.focus = true;
        self.onboarding_open = true;
        self.shell.push(ShellCmd::OpenOnboarding);
    }

    pub fn onboarding_action(&mut self, a: OnboardingAction) {
        match a {
            OnboardingAction::OpenSignup => platform::open_url(onboarding::SIGNUP_URL),
            OnboardingAction::OpenApiKeys => platform::open_url(onboarding::API_KEYS_URL),
            OnboardingAction::Check(key) => {
                if self.onboarding.checking {
                    return;
                }
                self.onboarding.checking = true;
                self.onboarding.error = None;
                let n = self.notifier.clone();
                std::thread::spawn(move || {
                    let ok = aai::check_key(&key);
                    n.send(UserEvent::OnboardingChecked(key, ok));
                });
            }
            OnboardingAction::Quit => self.shell.push(ShellCmd::Quit),
        }
    }

    /// Ключ із вікна першого запуску перевірено: працює — зберегти й почати; ні — сказати чому (неперевірений не беремо).
    fn onboarding_checked(&mut self, key: String, ok: Option<bool>) {
        self.onboarding.checking = false;
        vlog!(
            "перший запуск, перевірка ключа …{}: {}",
            key_tail(&key),
            match ok {
                Some(true) => "працює",
                Some(false) => "не прийнято",
                None => "немає зв'язку",
            }
        );
        match ok {
            Some(true) => {
                save_key_first(&key);
                self.last_good_key = Some(key_tail(&key));
                self.key_status.insert(key.clone(), KeyStatus::Works);
                self.onboarding = OnboardingModel::default();
                self.onboarding_open = false;
                self.shell.push(ShellCmd::CloseOnboarding);
                self.bar.show(BarState::message("checkmark", BarTint::Success, t("Ключ працює"), Some(t("можна диктувати"))), Some(2.5));
                self.shell.push(ShellCmd::OpenPanel(None));
            }
            Some(false) => self.onboarding.error = Some(OnboardingError::Rejected),
            None => self.onboarding.error = Some(OnboardingError::Offline),
        }
        self.refresh();
    }

    /// Ключ AssemblyAI із «Налаштувань»: у кінець списку (без повторів) чи замість того, що на місці `i`
    /// (решта лишаються як були), і одразу перевірити, чи AssemblyAI його приймає.
    fn save_key(&mut self, edit: KeyEdit, key: String) {
        let before = load_keys();
        let after = match edit {
            KeyEdit::Add => keys::append(&before, &key),
            KeyEdit::Replace(i) => keys::replace_at(&before, i, &key),
        };
        keys::save_keys(&after);
        // основний ключ (перший) — з нього й починати
        if after.first() == Some(&key) {
            self.last_good_key = Some(key_tail(&key));
        }
        match edit {
            KeyEdit::Replace(i) if i < before.len() => {
                vlog!("ключ AssemblyAI …{} замінено на …{}", key_tail(&before[i]), key_tail(&key));
                if !after.contains(&before[i]) {
                    self.key_status.remove(&before[i]);
                }
            }
            _ => vlog!("ключ AssemblyAI додано (…{}, {} із {})", key_tail(&key), after.iter().position(|k| *k == key).unwrap_or(0) + 1, after.len()),
        }
        self.prefs.key_input.clear();
        self.prefs.key_edit = None;
        self.prefs.key_offline = false;
        self.key_status.insert(key.clone(), KeyStatus::Checking);
        if self.phase == Phase::Idle {
            self.bar.show(BarState::message("key.fill", BarTint::Neutral, t("Перевіряю…"), None), Some(8.0));
        }
        let n = self.notifier.clone();
        std::thread::spawn(move || {
            let ok = aai::check_key(&key);
            n.send(UserEvent::KeyChecked(key, ok));
        });
        self.refresh();
    }

    /// Видалити ключ на місці `i` (останній лишається: без ключа Voice не диктує).
    fn delete_key(&mut self, i: usize) {
        let before = load_keys();
        if before.len() < 2 || i >= before.len() {
            return;
        }
        keys::save_keys(&keys::remove_at(&before, i));
        self.key_status.remove(&before[i]);
        vlog!("ключ AssemblyAI …{} видалено (лишилось {})", key_tail(&before[i]), before.len() - 1);
        self.refresh();
    }

    fn key_checked(&mut self, key: &str, ok: Option<bool>) {
        vlog!(
            "перевірка ключа …{}: {}",
            key_tail(key),
            match ok {
                Some(true) => "працює",
                Some(false) => "не прийнято",
                None => "не з'ясовано",
            }
        );
        match ok {
            Some(true) => self.key_status.insert(key.to_string(), KeyStatus::Works),
            Some(false) => self.key_status.insert(key.to_string(), KeyStatus::Rejected),
            None => self.key_status.remove(key),
        };
        self.prefs.key_offline = ok.is_none();
        self.refresh();
        if self.phase != Phase::Idle {
            return;
        }
        match ok {
            Some(true) => self.bar.show(BarState::message("checkmark", BarTint::Success, t("Ключ працює"), Some(t("можна диктувати"))), Some(2.5)),
            Some(false) => {
                self.sounds.play(Cue::Error);
                self.bar.show(
                    BarState::message("exclamationmark.triangle.fill", BarTint::Warning, t("Ключ не підходить"), Some(t("перевір і встав ще раз"))),
                    Some(4.0),
                );
            }
            None => self.bar.show(BarState::message("wifi.slash", BarTint::Neutral, t("Немає зв'язку"), Some(t("ключ перевіримо пізніше"))), Some(3.0)),
        }
        self.refresh();
    }

    // MARK: - Показ смужки (коли обираєш вигляд)

    fn preview_bar(&mut self) {
        if self.phase != Phase::Idle {
            return;
        }
        self.bar.begin_recording();
        self.bar.show(BarState::Recording, None);
        self.preview_until = Some(mono_now() + 2.6);
        self.preview_transcribing = false; // новий показ посеред «розпізнаю» — знову з голосу
    }

    /// Кадр смужки: у режимі показу — голос-приклад, потім «розпізнаю» і «готово».
    pub fn bar_frame(&mut self) -> bool {
        if let Some(until) = self.preview_until {
            let now = mono_now();
            if self.phase != Phase::Idle {
                self.preview_until = None;
            } else if now < until {
                let f = voice_bar::sample::sample_frame(2.6 - (until - now));
                self.bar.level(f.level, now, &f.bands);
            } else if now < until + 0.9 {
                if !self.preview_transcribing {
                    self.preview_transcribing = true;
                    self.bar.show(BarState::Transcribing, None);
                }
            } else {
                self.preview_until = None;
                self.preview_transcribing = false;
                self.bar.show(BarState::Done(i18n::words(12)), Some(1.2));
            }
        }
        self.bar.tick()
    }

    // MARK: - Записи і видалення програми

    /// Скільки місця займає звук (для налаштувань) — рахується, коли відкривають вікно і після змін.
    pub fn update_audio_usage(&mut self) {
        let (b, n) = voice_core::paths::audio_usage();
        self.prefs.audio_bytes = b;
        self.prefs.audio_files = n;
    }

    /// Видалити звук усіх диктовок, крім тієї, що саме записується чи розпізнається (і повторюється). Текст лишається.
    fn delete_audio(&mut self) {
        let busy: HashSet<String> = self
            .store
            .entries
            .iter()
            .filter(|e| e.busy() || self.retrying.contains(&e.id))
            .filter_map(|e| e.audio_file.clone())
            .collect();
        let (mut bytes, mut files) = (0u64, 0usize);
        if let Ok(rd) = std::fs::read_dir(voice_core::paths::audio_dir()) {
            for e in rd.flatten() {
                let p = e.path();
                if busy.contains(&p.display().to_string()) {
                    continue;
                }
                let len = e.metadata().map(|m| m.len()).unwrap_or(0);
                if std::fs::remove_file(&p).is_ok() {
                    bytes += len;
                    files += 1;
                }
            }
        }
        let gone: Vec<String> = self
            .store
            .entries
            .iter()
            .filter(|e| e.audio_file.as_deref().is_some_and(|f| !std::path::Path::new(f).exists()))
            .map(|e| e.id.clone())
            .collect();
        for id in gone {
            self.store.update(&id, |e| e.audio_file = None);
        }
        vlog!("видалено звук {files} диктовок ({})", voice_core::text::file_size(bytes));
        self.update_audio_usage();
        self.bar.show(
            BarState::message("checkmark", BarTint::Accent, t("Записи видалено"), Some(&tf("звільнено {0}", &[&i18n::size(bytes)]))),
            Some(2.5),
        );
    }

    /// Видалити Voice повністю: автозапуск, усі дані (історія, ключ, словник, записи, налаштування, журнал)
    /// і саму програму (її встановлювач-видалювач), потім вийти.
    fn uninstall(&mut self) {
        vlog!("видаляю Voice повністю");
        self.shutdown();
        platform::uninstall();
        self.shell.push(ShellCmd::Quit);
    }

    // MARK: - Вихід

    /// Вихід: запис, що йде, закривається як слід і лишається в історії.
    pub fn shutdown(&mut self) {
        if self.phase == Phase::Recording {
            if let Some(id) = self.current.clone() {
                let samples = self.recorder.stop();
                if let Some(l) = self.live.take() {
                    l.cancel();
                }
                let audio_s = samples.len() as f64 / WAV_RATE as f64;
                if audio_s >= MIN_RECORDING_SECONDS {
                    self.store.update(&id, |e| {
                        e.status = EntryStatus::Failed;
                        e.audio_s = audio_s;
                        e.error = Some("Перервано: Voice закрився посеред запису".into());
                        e.retryable = true;
                    });
                } else {
                    self.discard(&id);
                }
            }
        }
        vlog!("вихід (пропрацював {} с)", self.started.elapsed().as_secs());
    }
}

/// RMS шматка → 0…1 для смужки (перевірений levelFromRMS).
fn voice_core_level(rms: f32) -> f32 {
    voice_core::ported::support::level_from_rms(rms as f64).map(|v| v as f32).unwrap_or(0.0)
}

/// Чи є зв'язок з AssemblyAI (TCP до 443, 3 с).
fn reachable() -> bool {
    use std::net::ToSocketAddrs;
    let Ok(mut addrs) = ("api.assemblyai.com", 443).to_socket_addrs() else { return false };
    addrs.any(|a| std::net::TcpStream::connect_timeout(&a, Duration::from_secs(3)).is_ok())
}
