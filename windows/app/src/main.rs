//! Voice для Windows — диктовка: двічі Alt → говориш → ще раз Alt → текст під курсором (і в історії).
//! Живе в треї біля годинника. Те саме, що Voice для Mac: ті самі звуки, смужка, історія, налаштування.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::time::{Duration, Instant};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use voice::controller::{Controller, Notifier, ShellCmd, UserEvent};
use voice::gui::GuiWindow;
use voice::i18n::t;
use voice::model::Phase;
use voice::ui::panel::{self, Page};
use voice::ui::settings::Section;
use voice::{platform, theme, windows_ui};
use voice_core::time::mono_now;
use voice_core::vlog;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{WindowId, WindowLevel};

/// Пункти меню трею (тексти міняються разом із мовою інтерфейсу). Поки є нова версія — угорі ще
/// «Оновити до …» і розділювач.
struct MenuItems {
    menu: Menu,
    update: Option<(MenuItem, PredefinedMenuItem)>,
    settings: MenuItem,
    history: MenuItem,
    paste: MenuItem,
    copy: MenuItem,
    quit: MenuItem,
}

impl MenuItems {
    fn texts() -> [String; 5] {
        [
            t("Налаштування…").to_string(),
            format!("{}\tCtrl+Alt+H", t("Історія диктовок…")),
            format!("{}\tCtrl+Alt+V", t("Вставити останнє")),
            format!("{}\tCtrl+Alt+C", t("Скопіювати останнє")),
            t("Вийти з Voice").to_string(),
        ]
    }

    fn retitle(&self) {
        let [a, b, c, d, e] = Self::texts();
        self.settings.set_text(a);
        self.history.set_text(b);
        self.paste.set_text(c);
        self.copy.set_text(d);
        self.quit.set_text(e);
    }

    /// «Оновити до …» угорі меню: є нова версія — пункт (недоступний, поки завантажується й ставиться), немає — прибрати.
    fn sync_update(&mut self, want: Option<(String, bool)>) {
        match (want, &self.update) {
            (Some((title, enabled)), Some((item, _))) => {
                item.set_text(title);
                item.set_enabled(enabled);
            }
            (Some((title, enabled)), None) => {
                let item = MenuItem::new(title, enabled, None);
                let sep = PredefinedMenuItem::separator();
                if let Err(e) = self.menu.insert_items(&[&item, &sep], 0) {
                    vlog!("трей: пункт оновлення не додано ({e})");
                    return;
                }
                self.update = Some((item, sep));
            }
            (None, Some((item, sep))) => {
                let _ = self.menu.remove(item);
                let _ = self.menu.remove(sep);
                self.update = None;
            }
            (None, None) => {}
        }
    }
}

fn history_title() -> String {
    format!("{} · Voice", t("Історія"))
}

fn settings_title() -> String {
    format!("{} · Voice", t("Налаштування"))
}

struct Shell {
    ctl: Controller,
    notifier: Notifier,
    panel: Option<GuiWindow>,
    panel_h: f32,
    panel_shown_at: f64,
    history: Option<GuiWindow>,
    settings: Option<GuiWindow>,
    onboarding: Option<GuiWindow>,
    win_ui: windows_ui::WindowsUi,
    tray: Option<TrayIcon>,
    tray_phase: Option<Phase>,
    tray_rect: Option<(f64, f64, f64, f64)>,
    menu: Option<MenuItems>,
    started: bool,
}

fn setup_ctx(ctx: &egui::Context) {
    theme::install_fonts(ctx);
    theme::install_style(ctx);
}

impl Shell {
    // MARK: - Трей

    fn make_tray(&mut self) {
        let menu = Menu::new();
        let [a, b, c, d, e] = MenuItems::texts();
        let settings = MenuItem::new(a, true, None);
        let history = MenuItem::new(b, true, None);
        let paste = MenuItem::new(c, true, None);
        let copy = MenuItem::new(d, true, None);
        let quit = MenuItem::new(e, true, None);
        let _ = menu.append_items(&[&settings, &history, &paste, &copy, &PredefinedMenuItem::separator(), &quit]);
        self.menu = Some(MenuItems { menu: menu.clone(), update: None, settings, history, paste, copy, quit });
        let n = self.notifier.clone();
        TrayIconEvent::set_event_handler(Some(move |e| n.send(UserEvent::Tray(e))));
        let n = self.notifier.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e| n.send(UserEvent::Menu(e)))));
        let icon = voice::trayicon::icon(Phase::Idle);
        match TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip("Voice")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
        {
            Ok(t) => self.tray = Some(t),
            Err(e) => vlog!("трей: {e}"),
        }
        self.tray_phase = Some(Phase::Idle);
    }

    fn set_tray_phase(&mut self, p: Phase) {
        if self.tray_phase == Some(p) {
            return;
        }
        self.tray_phase = Some(p);
        if let Some(t) = &self.tray {
            let _ = t.set_icon(Some(voice::trayicon::icon(p)));
        }
    }

    fn tray_event(&mut self, el: &ActiveEventLoop, e: TrayIconEvent) {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } = e {
            self.tray_rect = Some((rect.position.x, rect.position.y, rect.size.width as f64, rect.size.height as f64));
            if self.ctl.onboarding_open {
                // поки ключа немає — лише вікно першого запуску
                self.open_onboarding(el);
            } else if self.ctl.panel_open {
                self.close_panel();
            } else if mono_now() - self.ctl.panel_closed_at > 0.25 {
                self.open_panel(el, None);
            }
        }
    }

    fn menu_event(&mut self, el: &ActiveEventLoop, e: MenuEvent) {
        let Some(m) = &self.menu else { return };
        let id = e.id;
        if m.update.as_ref().is_some_and(|(u, _)| id == *u.id()) {
            // оновлення: почати й показати панель із відсотками
            self.ctl.start_update();
            if !self.ctl.onboarding_open {
                self.open_panel(el, None);
            }
        } else if id == *m.settings.id() {
            if self.ctl.onboarding_open {
                self.open_onboarding(el);
            } else {
                self.close_panel();
                self.open_settings(el, None);
            }
        } else if id == *m.history.id() {
            self.ctl.handle(UserEvent::Key(platform::KeyAction::History));
        } else if id == *m.paste.id() {
            self.ctl.handle(UserEvent::Key(platform::KeyAction::PasteLast));
        } else if id == *m.copy.id() {
            self.ctl.handle(UserEvent::Key(platform::KeyAction::CopyLast));
        } else if id == *m.quit.id() {
            self.quit(el);
        }
    }

    // MARK: - Панель

    fn ensure_panel(&mut self, el: &ActiveEventLoop) {
        if self.panel.is_some() {
            return;
        }
        let attrs = winit::window::Window::default_attributes()
            .with_title("Voice")
            .with_inner_size(LogicalSize::new(panel::WIDTH as f64, self.panel_h as f64))
            .with_decorations(false)
            .with_resizable(false)
            .with_visible(false)
            .with_window_level(WindowLevel::AlwaysOnTop);
        #[cfg(windows)]
        let attrs = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs.with_skip_taskbar(true)
        };
        self.panel = GuiWindow::new(el, attrs, setup_ctx);
        if let Some(p) = &self.panel {
            platform::style_popup(&p.window);
        }
    }

    /// Поставити панель біля значка в треї (над панеллю задач, праворуч — під значок).
    fn place_panel(&mut self) {
        let Some(p) = &self.panel else { return };
        let scale = p.window.scale_factor();
        let w = panel::WIDTH as f64 * scale;
        let h = self.panel_h as f64 * scale;
        let (tx, ty, tw, th) = match self.tray_rect {
            Some(r) => r,
            None => {
                let a = platform::bar_area();
                (a.right as f64 - 120.0, a.bottom as f64, 24.0, 24.0)
            }
        };
        let area = platform::work_area_at((tx + tw / 2.0) as i32, (ty + th / 2.0) as i32);
        let margin = 12.0 * scale;
        self.ctl.panel.max_height = (((area.bottom - area.top) as f64 - 2.0 * margin) / scale) as f32;
        let x = (tx + tw / 2.0 - w / 2.0).clamp(area.left as f64 + margin, area.right as f64 - w - margin);
        // панель задач унизу — над нею; згори — під нею
        let y = if ty + th / 2.0 > (area.top + area.bottom) as f64 / 2.0 {
            area.bottom as f64 - h - margin
        } else {
            area.top as f64 + margin
        };
        p.window.set_outer_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
    }

    fn open_panel(&mut self, el: &ActiveEventLoop, page: Option<Page>) {
        self.ensure_panel(el);
        self.ctl.panel.page = page.unwrap_or(Page::Main);
        self.ctl.refresh();
        self.place_panel();
        if let Some(p) = &mut self.panel {
            p.window.set_visible(true);
            p.window.focus_window();
            p.request_repaint();
        }
        self.ctl.panel_open = true;
        self.panel_shown_at = mono_now();
    }

    fn close_panel(&mut self) {
        if !self.ctl.panel_open {
            return;
        }
        if let Some(p) = &self.panel {
            p.window.set_visible(false);
        }
        self.ctl.panel_open = false;
        self.ctl.panel_closed_at = mono_now();
        self.ctl.panel.page = Page::Main;
        self.ctl.panel.copied_id = None;
    }

    fn paint_panel(&mut self) {
        let Some(p) = self.panel.as_mut() else { return };
        let mut actions = Vec::new();
        let mut used = 0.0f32;
        let ctl = &mut self.ctl;
        p.paint(|ui| {
            panel::panel_ui(ui, &mut ctl.panel, &ctl.store, &ctl.retrying, &mut actions);
            used = ui.min_rect().height();
        });
        // висота — за вмістом, нижній край на місці
        if used > 80.0 && (used - self.panel_h).abs() > 0.5 {
            self.panel_h = used;
            let _ = p.window.request_inner_size(LogicalSize::new(panel::WIDTH as f64, used as f64));
            self.place_panel();
            if let Some(p) = &mut self.panel {
                p.request_repaint();
            }
        }
        for a in actions {
            self.ctl.panel_action(a);
        }
    }

    // MARK: - Вікна «Історія», «Налаштування», перший запуск

    fn open_history(&mut self, el: &ActiveEventLoop) {
        if self.history.is_none() {
            let attrs = winit::window::Window::default_attributes()
                .with_title(history_title())
                .with_inner_size(LogicalSize::new(voice::ui::history::WINDOW_SIZE.x as f64, voice::ui::history::WINDOW_SIZE.y as f64))
                .with_min_inner_size(LogicalSize::new(voice::ui::history::MIN_SIZE.x as f64, voice::ui::history::MIN_SIZE.y as f64))
                .with_theme(Some(winit::window::Theme::Dark))
                .with_window_icon(voice::trayicon::window_icon());
            self.history = GuiWindow::new(el, attrs, setup_ctx);
        }
        if let Some(w) = &mut self.history {
            w.window.set_visible(true);
            w.window.set_minimized(false);
            w.window.focus_window();
            w.request_repaint();
        }
    }

    fn open_settings(&mut self, el: &ActiveEventLoop, section: Option<Section>) {
        let fresh = self.settings.is_none();
        if fresh {
            let size = voice::ui::settings::WINDOW_SIZE;
            let min = voice::ui::settings::MIN_SIZE;
            let attrs = winit::window::Window::default_attributes()
                .with_title(settings_title())
                .with_inner_size(LogicalSize::new(size.x as f64, size.y as f64))
                .with_min_inner_size(LogicalSize::new(min.x as f64, min.y as f64))
                .with_visible(false)
                .with_theme(Some(winit::window::Theme::Dark))
                .with_window_icon(voice::trayicon::window_icon());
            self.settings = GuiWindow::new(el, attrs, setup_ctx);
        }
        self.ctl.prepare_settings(section);
        self.ctl.settings_open = true;
        if let Some(w) = &mut self.settings {
            if fresh {
                center(el, &w.window);
            }
            w.window.set_visible(true);
            w.window.set_minimized(false);
            w.window.focus_window();
            w.request_repaint();
        }
    }

    fn close_settings(&mut self) {
        if let Some(w) = &self.settings {
            w.window.set_visible(false);
        }
        self.ctl.settings_open = false;
        self.ctl.prefs.reset_transient();
    }

    fn open_onboarding(&mut self, el: &ActiveEventLoop) {
        let fresh = self.onboarding.is_none();
        if fresh {
            let size = voice::ui::onboarding::WINDOW_SIZE;
            let attrs = winit::window::Window::default_attributes()
                .with_title("Voice")
                .with_inner_size(LogicalSize::new(size.x as f64, size.y as f64))
                .with_resizable(false)
                .with_visible(false)
                .with_theme(Some(winit::window::Theme::Dark))
                .with_window_icon(voice::trayicon::window_icon());
            self.onboarding = GuiWindow::new(el, attrs, setup_ctx);
        }
        if let Some(w) = &mut self.onboarding {
            if fresh {
                center(el, &w.window);
            }
            w.window.set_visible(true);
            w.window.set_minimized(false);
            w.window.focus_window();
            w.request_repaint();
        }
    }

    fn close_onboarding(&mut self) {
        if let Some(w) = self.onboarding.take() {
            w.window.set_visible(false);
        }
    }

    /// Мова інтерфейсу змінилась: меню трею, заголовки вікон, усе перемалювати.
    fn retitle(&mut self) {
        if let Some(m) = &mut self.menu {
            m.retitle();
            m.sync_update(self.ctl.update_menu());
        }
        if let Some(w) = &self.history {
            w.window.set_title(&history_title());
        }
        if let Some(w) = &self.settings {
            w.window.set_title(&settings_title());
        }
        for w in [&mut self.panel, &mut self.history, &mut self.settings, &mut self.onboarding].into_iter().flatten() {
            w.request_repaint();
        }
    }

    fn close_history(&mut self) {
        if let Some(w) = &self.history {
            w.window.set_visible(false);
        }
        self.win_ui.history_closed(&mut self.ctl);
    }

    // MARK: - Команди програми

    fn run_shell(&mut self, el: &ActiveEventLoop) {
        let cmds: Vec<ShellCmd> = std::mem::take(&mut self.ctl.shell);
        for c in cmds {
            match c {
                ShellCmd::OpenPanel(page) => self.open_panel(el, page),
                ShellCmd::ClosePanel => self.close_panel(),
                ShellCmd::TogglePanel => {
                    if self.ctl.panel_open {
                        self.close_panel()
                    } else {
                        self.open_panel(el, None)
                    }
                }
                ShellCmd::OpenHistory => {
                    let visible = self.history.as_ref().is_some_and(|w| w.window.is_visible() == Some(true));
                    if visible {
                        self.close_history();
                    } else {
                        self.open_history(el);
                    }
                }
                ShellCmd::ShowHistory(sel) => {
                    self.win_ui.history_opened(sel);
                    self.open_history(el);
                }
                ShellCmd::CloseHistory => self.close_history(),
                ShellCmd::OpenSettings(section) => self.open_settings(el, section),
                ShellCmd::CloseSettings => self.close_settings(),
                ShellCmd::OpenOnboarding => self.open_onboarding(el),
                ShellCmd::CloseOnboarding => self.close_onboarding(),
                ShellCmd::LanguageChanged => self.retitle(),
                ShellCmd::TrayIcon(p) => self.set_tray_phase(p),
                ShellCmd::UpdateMenu => {
                    let want = self.ctl.update_menu();
                    if let Some(m) = &mut self.menu {
                        m.sync_update(want);
                    }
                }
                ShellCmd::Quit => self.quit(el),
            }
        }
        if let Some(p) = &mut self.panel {
            if self.ctl.panel_open {
                p.request_repaint();
            }
        }
        if self.ctl.settings_open {
            if let Some(w) = &mut self.settings {
                w.request_repaint();
            }
        }
        if self.ctl.onboarding_open {
            if let Some(w) = &mut self.onboarding {
                w.request_repaint();
            }
        }
    }

    fn quit(&mut self, el: &ActiveEventLoop) {
        self.ctl.shutdown();
        self.tray = None;
        el.exit();
    }
}

impl ApplicationHandler<UserEvent> for Shell {
    fn new_events(&mut self, el: &ActiveEventLoop, cause: StartCause) {
        if cause == StartCause::Init && !self.started {
            self.started = true;
            self.make_tray();
            self.ctl.launch();
            self.ensure_panel(el);
        }
    }

    fn resumed(&mut self, _el: &ActiveEventLoop) {}

    fn user_event(&mut self, el: &ActiveEventLoop, e: UserEvent) {
        match e {
            UserEvent::Tray(t) => self.tray_event(el, t),
            UserEvent::Menu(m) => self.menu_event(el, m),
            other => self.ctl.handle(other),
        }
        self.run_shell(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let is = |w: &Option<GuiWindow>| w.as_ref().is_some_and(|w| w.window.id() == id);
        if is(&self.panel) {
            match &event {
                WindowEvent::RedrawRequested => {
                    self.paint_panel();
                    self.run_shell(el);
                    return;
                }
                WindowEvent::Focused(false) => {
                    // клацнули деінде — закрити (але не одразу після відкриття: фокус ще встановлюється)
                    if mono_now() - self.panel_shown_at > 0.3 {
                        self.close_panel();
                    }
                    return;
                }
                WindowEvent::CloseRequested => {
                    self.close_panel();
                    return;
                }
                WindowEvent::KeyboardInput { event: k, .. }
                    if k.state == ElementState::Pressed && k.logical_key == Key::Named(NamedKey::Escape) =>
                {
                    // Esc: зі сторінки — назад, з головної — закрити
                    if self.ctl.panel.page != Page::Main {
                        self.ctl.panel.page = self.ctl.panel.page.parent();
                        if let Some(p) = &mut self.panel {
                            p.request_repaint();
                        }
                    } else {
                        self.close_panel();
                    }
                    return;
                }
                _ => {}
            }
            if let Some(p) = &mut self.panel {
                if p.on_event(&event) {
                    p.request_repaint();
                }
            }
            return;
        }
        if is(&self.history) {
            match &event {
                WindowEvent::RedrawRequested => {
                    if let Some(w) = self.history.as_mut() {
                        self.win_ui.paint_history(w, &mut self.ctl);
                    }
                    self.after_window_actions(el);
                    return;
                }
                WindowEvent::CloseRequested => {
                    self.close_history();
                    return;
                }
                WindowEvent::KeyboardInput { event: k, .. }
                    if k.state == ElementState::Pressed && k.logical_key == Key::Named(NamedKey::Escape) =>
                {
                    self.close_history();
                    return;
                }
                _ => {}
            }
            if let Some(w) = &mut self.history {
                if w.on_event(&event) {
                    w.request_repaint();
                }
            }
            return;
        }
        if is(&self.settings) {
            match &event {
                WindowEvent::RedrawRequested => {
                    if let Some(w) = self.settings.as_mut() {
                        self.win_ui.paint_settings(w, &mut self.ctl);
                    }
                    self.after_window_actions(el);
                    return;
                }
                WindowEvent::CloseRequested => {
                    self.close_settings();
                    return;
                }
                WindowEvent::KeyboardInput { event: k, .. }
                    if k.state == ElementState::Pressed && k.logical_key == Key::Named(NamedKey::Escape) =>
                {
                    self.close_settings();
                    return;
                }
                _ => {}
            }
            if let Some(w) = &mut self.settings {
                if w.on_event(&event) {
                    w.request_repaint();
                }
            }
            return;
        }
        if is(&self.onboarding) {
            match &event {
                WindowEvent::RedrawRequested => {
                    if let Some(w) = self.onboarding.as_mut() {
                        self.win_ui.paint_onboarding(w, &mut self.ctl);
                    }
                    self.after_window_actions(el);
                    return;
                }
                // без ключа Voice нічого не вміє: закрити вікно — вийти
                WindowEvent::CloseRequested => {
                    vlog!("вікно першого запуску закрито — виходжу");
                    self.quit(el);
                    return;
                }
                _ => {}
            }
            if let Some(w) = &mut self.onboarding {
                if w.on_event(&event) {
                    w.request_repaint();
                }
            }
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.ctl.run_timers();
        let bar_running = self.ctl.bar_frame();
        self.run_shell(el);
        let now = Instant::now();
        let mut next: Option<Instant> = self.ctl.next_timer();
        let mut consider = |t: Option<Instant>| {
            if let Some(t) = t {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        };
        if bar_running {
            consider(Some(now + Duration::from_millis(16)));
        }
        for w in [&self.panel, &self.history, &self.settings, &self.onboarding].into_iter().flatten() {
            if w.window.is_visible() != Some(false) {
                if w.due(now) {
                    w.window.request_redraw();
                }
                consider(w.repaint_at.filter(|t| *t > now));
            }
        }
        match next {
            Some(t) => el.set_control_flow(ControlFlow::WaitUntil(t.max(now + Duration::from_millis(1)))),
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }
}

impl Shell {
    /// Дії з вікон → програма (і «‹ Назад» з історії — у панель).
    fn after_window_actions(&mut self, el: &ActiveEventLoop) {
        for a in self.win_ui.take_requests() {
            match a {
                windows_ui::Request::BackFromHistory => {
                    self.close_history();
                    self.open_panel(el, None);
                }
            }
        }
        self.run_shell(el);
    }
}

/// Поставити вікно посередині основного екрана.
fn center(el: &ActiveEventLoop, w: &winit::window::Window) {
    let Some(m) = el.primary_monitor().or_else(|| w.current_monitor()) else { return };
    let (mp, ms, ws) = (m.position(), m.size(), w.outer_size());
    let x = mp.x + (ms.width as i32 - ws.width as i32) / 2;
    let y = mp.y + (ms.height as i32 - ws.height as i32) / 2;
    w.set_outer_position(PhysicalPosition::new(x.max(mp.x), y.max(mp.y)));
}

fn main() {
    voice_core::paths::ensure_dirs();
    // Другий екземпляр не потрібен: два слухачі клавіш вставили б текст двічі.
    if !platform::single_instance() {
        vlog!("уже працює інший Voice — цей виходить");
        return;
    }
    let el = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            vlog!("цикл подій не запустився: {e}");
            return;
        }
    };
    let notifier = Notifier::new(el.create_proxy());
    let ctl = Controller::new(notifier.clone());
    let mut shell = Shell {
        ctl,
        notifier,
        panel: None,
        panel_h: 470.0,
        panel_shown_at: -10.0,
        history: None,
        settings: None,
        onboarding: None,
        win_ui: windows_ui::WindowsUi::default(),
        tray: None,
        tray_phase: None,
        tray_rect: None,
        menu: None,
        started: false,
    };
    let _ = el.run_app(&mut shell);
}
