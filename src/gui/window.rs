//! Opens the window on Linux and Macs, with eframe.

use std::sync::Arc;

use super::{App, theme};

struct Adapter(App);

impl eframe::App for Adapter {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.0.logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.0.ui(ui);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.0.on_exit();
    }
}

/// Returns once the window has been closed.
pub fn run(
    viewport: egui::ViewportBuilder,
    create: impl FnOnce(&egui::Context) -> App + 'static,
) -> Result<(), String> {
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut options = eframe::NativeOptions {
        // On a Mac, the icon comes with the app.
        viewport: viewport.with_icon(if cfg!(target_os = "macos") {
            egui::IconData::default()
        } else {
            theme::icon()
        }),
        renderer: eframe::Renderer::Glow,
        // See `SystemFonts`.
        system_font_fallback: false,
        ..Default::default()
    };
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        // The app as a whole only lives in the menu bar, but its window is a normal one.
        options.event_loop_builder = Some(Box::new(|builder| {
            builder.with_activation_policy(ActivationPolicy::Regular);
        }));
    }
    let create: eframe::AppCreator<'_> = Box::new(|cc| {
        let fonts = theme::SystemFonts::default();
        cc.egui_ctx.add_font_provider(Arc::new(fonts));
        Ok(Box::new(Adapter(create(&cc.egui_ctx))))
    });
    eframe::run_native("jellybeacon", options, create).map_err(|e| e.to_string())
}
