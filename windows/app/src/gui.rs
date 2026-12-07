//! Вікно з egui: winit-вікно + свій egui::Context + свій wgpu-маляр. Кожне вікно Voice (панель, історія, звуки)
//! — окремий GuiWindow; вікно не знищується, а ховається, щоб наступне відкриття було миттєвим.
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes};

pub struct GuiWindow {
    pub window: Arc<Window>,
    pub ctx: egui::Context,
    state: egui_winit::State,
    painter: egui_wgpu::winit::Painter,
    viewport: egui::ViewportId,
    /// Коли перемалювати наступного разу (egui просив анімацію чи відкладене оновлення).
    pub repaint_at: Option<Instant>,
}

impl GuiWindow {
    pub fn new(event_loop: &ActiveEventLoop, attrs: WindowAttributes, setup: impl FnOnce(&egui::Context)) -> Option<GuiWindow> {
        let window = Arc::new(event_loop.create_window(attrs).ok()?);
        let ctx = egui::Context::default();
        setup(&ctx);
        let viewport = egui::ViewportId::ROOT;
        let mut painter = pollster::block_on(egui_wgpu::winit::Painter::new(
            ctx.clone(),
            egui_wgpu::WgpuConfiguration::default(),
            false,
            egui_wgpu::RendererOptions::default(),
        ));
        if let Err(e) = pollster::block_on(painter.set_window(viewport, Some(window.clone()))) {
            voice_core::vlog!("вікно: wgpu не запустився: {e}");
            return None;
        }
        let state = egui_winit::State::new(
            ctx.clone(),
            viewport,
            &window,
            Some(window.scale_factor() as f32),
            None,
            painter.max_texture_side(),
        );
        Some(GuiWindow { window, ctx, state, painter, viewport, repaint_at: Some(Instant::now()) })
    }

    /// Подія вікна. true — треба перемалювати.
    pub fn on_event(&mut self, event: &WindowEvent) -> bool {
        if let WindowEvent::Resized(size) = event {
            if let (Some(w), Some(h)) = (std::num::NonZeroU32::new(size.width), std::num::NonZeroU32::new(size.height)) {
                self.painter.on_window_resized(self.viewport, w, h);
            }
        }
        let r = self.state.on_window_event(&self.window, event);
        r.repaint
    }

    pub fn request_repaint(&mut self) {
        self.repaint_at = Some(Instant::now());
        self.window.request_redraw();
    }

    /// Намалювати кадр. `ui` малює весь вміст вікна.
    pub fn paint(&mut self, mut ui: impl FnMut(&mut egui::Ui)) {
        let input = self.state.take_egui_input(&self.window);
        let mut out = self.ctx.run_ui(input, |u| ui(u));
        self.state.handle_platform_output(&self.window, std::mem::take(&mut out.platform_output));
        let clipped = self.ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
        self.painter.paint_and_update_textures(
            self.viewport,
            out.pixels_per_point,
            [0.0, 0.0, 0.0, 1.0],
            &clipped,
            &mut out.textures_delta,
            Vec::new(),
            &self.window,
        );
        let delay = out.viewport_output.get(&self.viewport).map(|v| v.repaint_delay).unwrap_or(Duration::MAX);
        self.repaint_at = if delay == Duration::ZERO {
            Some(Instant::now())
        } else if delay < Duration::from_secs(3600) {
            Some(Instant::now() + delay)
        } else {
            None
        };
        // команди вікну, які дав інтерфейс (закрити, розміри тощо) — обробляє власник вікна
        if let Some(v) = out.viewport_output.get(&self.viewport) {
            for c in &v.commands {
                if let egui::ViewportCommand::InnerSize(s) = c {
                    let _ = self.window.request_inner_size(winit::dpi::LogicalSize::new(s.x, s.y));
                }
            }
        }
    }

    /// Час перемалювати?
    pub fn due(&self, now: Instant) -> bool {
        self.repaint_at.is_some_and(|t| t <= now)
    }
}
