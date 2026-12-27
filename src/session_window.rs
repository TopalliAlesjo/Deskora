//! Size and state of the window, and what is remembered between sessions.
use eframe::egui::{self, Vec2};
use std::time::{Duration, Instant};

/// The start window keeps this size: panels open inside it, because resizing a native window
/// on every animation frame makes the whole interface stutter.
pub const HOME_SIZE: [f32; 2] = [480., 740.];
pub const HOME_MIN_SIZE: [f32; 2] = [420., 320.];
pub const SESSION_SIZE: [f32; 2] = [1100., 760.];

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMode {
    Fullscreen,
    Maximized,
    Window,
}
/// How the remote screen fits the space available.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayMode {
    Fill,
    Fit,
    Actual,
}
impl DisplayMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Fill => "Riempi",
            Self::Fit => "Adatta",
            Self::Actual => "100%",
        }
    }
    pub fn size(self, native: Vec2, available: Vec2) -> Vec2 {
        match self {
            Self::Fill => available,
            Self::Fit => native * (available.x / native.x).min(available.y / native.y),
            Self::Actual => native,
        }
    }
}

/// How the session window looked the last time; the first session opens in full screen.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct SessionWindow {
    pub mode: WindowMode,
    /// Inner size used when the window is neither maximized nor in full screen.
    pub size: [f32; 2],
}
impl Default for SessionWindow {
    fn default() -> Self {
        Self {
            mode: WindowMode::Fullscreen,
            size: SESSION_SIZE,
        }
    }
}
impl SessionWindow {
    /// The same preference after seeing the window in `mode` with this inner size.
    pub fn updated(self, mode: WindowMode, size: Vec2) -> Self {
        let usable = size.is_finite() && size.x >= HOME_MIN_SIZE[0] && size.y >= HOME_MIN_SIZE[1];
        Self {
            mode,
            size: if mode == WindowMode::Window && usable {
                [size.x.round(), size.y.round()]
            } else {
                self.size
            },
        }
    }
}
/// Reports a window state only once it has stopped changing. Opening, resizing and leaving
/// full screen take several frames, whose intermediate sizes must not be remembered.
#[derive(Default)]
pub struct WindowWatch {
    pub seen: Option<(SessionWindow, Instant)>,
}
impl WindowWatch {
    const SETTLE: Duration = Duration::from_millis(500);
    pub fn settled(&mut self, current: SessionWindow, now: Instant) -> bool {
        match self.seen {
            Some((seen, since)) if seen == current => now.duration_since(since) >= Self::SETTLE,
            _ => {
                self.seen = Some((current, now));
                false
            }
        }
    }
}

/// Resizes the window around its center, keeping it on the screen.
pub fn resize_window(ctx: &egui::Context, size: [f32; 2]) {
    let mut size = Vec2::from(size);
    let position = ctx.input(|i| {
        let outer = i.viewport().outer_rect?;
        let inner = i.viewport().inner_rect?;
        let decorations = outer.size() - inner.size();
        // The size may come from a larger monitor.
        if let Some(monitor) = i.viewport().monitor_size {
            size = size.min((monitor - decorations).max(Vec2::from(HOME_MIN_SIZE)));
        }
        let mut min = outer.center() - (size + decorations) * 0.5;
        if let Some(monitor) = i.viewport().monitor_size
            && outer.min.x >= 0.
            && outer.min.y >= 0.
        {
            // Single-monitor coordinates: keep the title bar reachable.
            min = min
                .max(egui::Pos2::ZERO)
                .min((monitor - size - decorations).max(Vec2::ZERO).to_pos2());
        }
        Some(min)
    });
    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
    if let Some(position) = position {
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(position));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Preferences;

    #[test]
    fn session_scaling_fills_the_viewport_without_cropping_and_keeps_alternatives() {
        let native = Vec2::new(1920., 1080.);
        for available in [
            Vec2::new(1920., 1038.),
            Vec2::new(580., 478.),
            Vec2::new(2560., 1398.),
        ] {
            assert_eq!(DisplayMode::Fill.size(native, available), available);
            let fit = DisplayMode::Fit.size(native, available);
            assert!(fit.x <= available.x + 0.01 && fit.y <= available.y + 0.01);
            assert!((fit.x / fit.y - 16. / 9.).abs() < 0.001);
            assert_eq!(DisplayMode::Actual.size(native, available), native);
        }
    }

    #[test]
    fn session_window_starts_in_full_screen_and_remembers_the_last_state() {
        // Preferences written by earlier versions have no session window.
        let prefs: Preferences = serde_json::from_str(r#"{"port":5901}"#).unwrap();
        let first = prefs.session_window;
        assert_eq!(first.mode, WindowMode::Fullscreen);

        let window = first.updated(WindowMode::Window, Vec2::new(1300., 800.));
        assert_eq!(window.size, [1300., 800.]);
        // Full screen and maximized keep the size to go back to.
        for mode in [WindowMode::Fullscreen, WindowMode::Maximized] {
            let large = window.updated(mode, Vec2::new(2560., 1440.));
            assert_eq!((large.mode, large.size), (mode, [1300., 800.]));
        }
        let tiny = window.updated(WindowMode::Window, Vec2::ZERO);
        assert_eq!(tiny.size, [1300., 800.]);
        let json = serde_json::to_string(&window).unwrap();
        assert_eq!(
            serde_json::from_str::<SessionWindow>(&json).unwrap(),
            window
        );
    }
    #[test]
    fn passing_window_states_are_not_remembered() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let full = SessionWindow::default();
        let window = full.updated(WindowMode::Window, Vec2::new(480., 740.));
        let mut watch = WindowWatch::default();
        assert!(!watch.settled(window, at(0)));
        assert!(!watch.settled(window, at(300)));
        assert!(!watch.settled(full, at(600)));
        assert!(!watch.settled(full, at(900)));
        assert!(watch.settled(full, at(1100)));
    }
}
