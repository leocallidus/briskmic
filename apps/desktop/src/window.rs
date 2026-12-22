use super::*;
use std::sync::Arc;

const WINDOW_ICON: &[u8] = include_bytes!("../../../assets/brand/briskmic-128.png");

// Wayland does not support hiding a winit window. Only the native window and
// its renderer are transient; session, settings, hotkey host and tray outlive it.
#[derive(PartialEq, Eq)]
pub(super) enum Destination {
    Window(Option<String>),
    Tray,
    Exit,
}

struct AppWindow<'a> {
    app: &'a mut Desktop,
    logo: TextureHandle,
    snapshot: Snapshot,
}

impl Desktop {
    pub(super) fn run(&mut self) -> anyhow::Result<()> {
        let icon = Arc::new(eframe::icon_data::from_png_bytes(WINDOW_ICON)?);
        let mut destination = Destination::Window(None);
        loop {
            match destination {
                Destination::Exit => return Ok(()),
                Destination::Tray => self.wait_in_tray(),
                Destination::Window(token) => self.show_window(&icon, token)?,
            }
            destination = self.next.take().unwrap_or(Destination::Exit);
        }
    }

    fn show_window(&mut self, icon: &Arc<IconData>, token: Option<String>) -> anyhow::Result<()> {
        let options = eframe::NativeOptions {
            viewport: ViewportBuilder::default()
                .with_inner_size(self.prefs.size)
                .with_min_inner_size([480., 420.])
                .with_app_id(APP_ID)
                .with_icon(icon.clone()),
            run_and_return: true,
            ..Default::default()
        };
        let token_for_build = token.clone();
        let result = eframe::run_native(
            APP_ID,
            options,
            Box::new(|cc| {
                if let Some(window) = cc.winit_window()
                    && let Err(e) = platform::configure_window(window, Some(icon), token_for_build)
                {
                    eprintln!("briskmic: window configure: {e}");
                }
                let ctx = &cc.egui_ctx;
                visual::fonts(ctx);
                self.theme(ctx);
                self.platform.set_window(Some(ctx.clone()));
                let img = image::load_from_memory(visual::MARK)?.into_rgba8();
                let logo = ctx.load_texture(
                    APP_ID,
                    ColorImage::from_rgba_unmultiplied([64, 64], &img),
                    TextureOptions::LINEAR,
                );
                let snapshot = self.engine.snapshot();
                Ok(Box::new(AppWindow {
                    app: self,
                    logo,
                    snapshot,
                }))
            }),
        );
        self.platform.set_window(None);
        result.map_err(|e| anyhow::anyhow!("{e}"))
    }

    pub(super) fn finish_window(&mut self, ctx: &Context, next: Destination) {
        self.next = Some(next);
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    pub(super) fn minimize(&mut self, ctx: &Context) {
        if self.tray_available {
            self.finish_window(ctx, Destination::Tray);
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
    }

    fn wait_in_tray(&mut self) {
        while self.next.is_none() {
            let s = self.engine.snapshot();
            self.poll(&s);
            self.tray_update(&s, true);
            self.handle_events(None);
            if self.next.is_some() {
                break;
            }
            // Events are delivered directly even when no egui repaint occurs.
            let wait = if self.needs_poll(&s) {
                Duration::from_millis(50)
            } else {
                Duration::from_millis(150)
            };
            if let Some(event) = self.platform.wait_event(wait) {
                self.handle_platform_event(event, None);
            }
        }
    }
}

impl eframe::App for AppWindow<'_> {
    fn logic(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        let app = &mut *self.app;
        if app.next.is_some() {
            return;
        }
        app.handle_events(frame.winit_window().map(Arc::as_ref));
        if app.next.is_some() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        self.snapshot = app.engine.snapshot();
        let s = &self.snapshot;
        app.poll(s);
        app.tray_update(s, false);
        if ctx.input(|i| i.viewport().close_requested()) {
            if app.prefs.close_to_tray && app.tray_available {
                // Closing the window keeps the process in the tray (default).
                app.next = Some(Destination::Tray);
            } else if app.confirm_exit(s) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                app.dlg = Some(Dialog::Close);
            }
        }
        if app.needs_poll(s) {
            let delay = if (s.mic.phase.active() || s.speakers.phase.active())
                && !ctx.input(|i| i.viewport().minimized.unwrap_or(false))
            {
                34
            } else {
                150
            };
            ctx.request_repaint_after(Duration::from_millis(delay));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.app.draw(ui, &self.logo, &self.snapshot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_matches_launcher_and_has_a_square_icon() {
        let desktop = include_str!("../../../packaging/linux/briskmic.desktop");
        assert_eq!(APP_ID, "briskmic");
        for key in ["Exec", "Icon", "StartupWMClass"] {
            let expected = format!("{key}={APP_ID}");
            assert!(desktop.lines().any(|line| line == expected));
        }
        let icon = eframe::icon_data::from_png_bytes(WINDOW_ICON).unwrap();
        assert_eq!((icon.width, icon.height), (128, 128));
    }
}
