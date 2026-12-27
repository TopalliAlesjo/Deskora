//! Moves the window between the start screen and the session.
use super::*;

impl App {
    /// Brings the window back to its startup size and position. Leaving full screen takes
    /// Windows a few frames and then restores the old size, so check until it is really done.
    pub(super) fn restore_window(&mut self, ctx: &egui::Context) {
        let Some(since) = self.restoring_since else {
            return;
        };
        let (outer, inner, fullscreen, maximized) = ctx.input(|i| {
            let v = i.viewport();
            (
                v.outer_rect,
                v.inner_rect,
                v.fullscreen == Some(true),
                v.maximized == Some(true),
            )
        });
        let (position, size) = match self.start_window {
            Some((position, size)) => (Some(position), size),
            None => (None, Vec2::from(HOME_SIZE)),
        };
        let resized = inner.is_some_and(|r| (r.size() - size).abs().max_elem() < 1.5);
        let moved = position.is_none_or(|p| outer.is_some_and(|r| (r.min - p).length() < 1.5));
        if (resized && moved && !fullscreen && !maximized)
            || since.elapsed() > Duration::from_secs(2)
        {
            self.restoring_since = None;
            return;
        }
        // Keep the content hidden until the window is ready, then play the entrance.
        self.screen_since = Instant::now();
        if fullscreen {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        } else if maximized {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            if let Some(position) = position {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(position));
            }
        }
        ctx.request_repaint_after(Duration::from_millis(16));
    }
    /// Opens the session as the user left the last one.
    pub(super) fn open_session_window(&mut self, ctx: &egui::Context) {
        self.window_watch = WindowWatch::default();
        if self.args.screenshot.is_some() {
            resize_window(ctx, self.args.screenshot_size.unwrap_or(SESSION_SIZE));
            return;
        }
        if self.fullscreen {
            // Already chosen from the start window.
            return;
        }
        let SessionWindow { mode, size } = self.prefs.session_window;
        // Also in the other modes: it is the size the window goes back to when leaving them.
        resize_window(ctx, size);
        match mode {
            WindowMode::Fullscreen => {
                self.fullscreen = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
            WindowMode::Maximized => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            }
            WindowMode::Window => {}
        }
    }
    pub(super) fn remember_session_window(&mut self, ctx: &egui::Context) {
        let seen = ctx.input(|i| {
            let v = i.viewport();
            if v.minimized == Some(true) {
                return None;
            }
            let mode = if v.fullscreen == Some(true) {
                WindowMode::Fullscreen
            } else if v.maximized == Some(true) {
                WindowMode::Maximized
            } else {
                WindowMode::Window
            };
            Some((mode, v.inner_rect?.size()))
        });
        let Some((mode, size)) = seen else {
            self.window_watch = WindowWatch::default();
            return;
        };
        let current = self.prefs.session_window.updated(mode, size);
        if self.window_watch.settled(current, Instant::now())
            && current != self.prefs.session_window
        {
            self.prefs.session_window = current;
            self.save_later();
        }
    }
}
