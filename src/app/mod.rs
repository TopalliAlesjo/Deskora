//! Application state and frame loop. Each submodule adds one responsibility to `App`.
mod connection;
mod desktop;
mod dialogs;
mod home;
mod remote_input;
mod scaler;
mod screenshot;
mod session_options;
mod storage;
mod window;

use crate::{
    args::Args,
    input, platform,
    preferences::{Loaded, Preferences, Recent},
    rfb::{self, DEFAULT_PORT, LISTEN_PORT, Quality, Session},
    session_window::*,
    theme::{self, *},
    widgets::*,
};
use desktop::{SessionInfo, ToolbarReveal};
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use scaler::Scaler;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub struct App {
    brand_icon: egui::TextureHandle,
    host: String,
    password: String,
    prefs: Preferences,
    port_text: String,
    listen_text: String,
    options: bool,
    help: bool,
    show_password: bool,
    password_open: bool,
    remember_password: bool,
    /// Move the focus to the password field as soon as it is drawn.
    focus_password: bool,
    /// The current session was started by the remote computer.
    listening: bool,
    /// When the current screen appeared, for its entrance animation.
    screen_since: Instant,
    /// Outer position and inner size of the window at startup.
    start_window: Option<(egui::Pos2, Vec2)>,
    /// Set after a session, until the window is back to `start_window`.
    restoring_since: Option<Instant>,
    first_image_at: Option<Instant>,
    /// False when saving would destroy a file that could not be read.
    prefs_writable: bool,
    /// Preferences changed and not written yet.
    unsaved_since: Option<Instant>,
    error: Option<rfb::Failure>,
    notice: Option<String>,
    session: Option<Session>,
    texture: Option<egui::TextureHandle>,
    texture_size: [usize; 2],
    scaler: Option<Arc<Scaler>>,
    cursor_texture: Option<egui::TextureHandle>,
    cursor_size: Vec2,
    cursor_hot: Vec2,
    reveal: ToolbarReveal,
    fullscreen: bool,
    window_watch: WindowWatch,
    remembered: bool,
    keyboard: input::RemoteKeyboard,
    wheel: input::RemoteWheel,
    pointer_mask: u8,
    last_pointer: (u16, u16),
    remote_focus: bool,
    /// Give the keyboard to the remote screen as soon as it is drawn.
    focus_remote: bool,
    clipboard: Option<arboard::Clipboard>,
    last_clipboard: String,
    last_clipboard_check: Instant,
    clipboard_sequence: Option<u32>,
    fps_at: Instant,
    fps_frames: u64,
    fps: f64,
    bell: u64,
    args: Args,
    frames: u32,
    shot_requested: bool,
}
impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Args) -> Self {
        theme::apply(&cc.egui_ctx);
        let loaded = if args.screenshot.is_none() {
            Preferences::load()
        } else {
            Loaded {
                prefs: Preferences::default(),
                notice: None,
                writable: false,
            }
        };
        let mut prefs = loaded.prefs;
        if args.sample_recents {
            prefs.recent = ["192.168.1.11", "studio-mac.local", "10.0.0.25"]
                .into_iter()
                .map(|host| Recent {
                    host: host.into(),
                    port: DEFAULT_PORT,
                    secret: None,
                })
                .collect();
            prefs.recent[0].secret = Some("esempio".into());
        }
        if let Some(port) = args.port {
            prefs.port = port;
        }
        let port_text = prefs.port.to_string();
        let listen_text = prefs.listen_port.to_string();
        let mut host = args.connect.clone().unwrap_or_default();
        let auto = args.connect.is_some();
        let options = args.options;
        let help = args.help;
        let mut password = String::new();
        let password_open = auto || args.password_stdin || args.show_password;
        if args.show_password && host.is_empty() {
            host = "192.168.1.10".into();
        }
        if args.password_stdin {
            use std::io::{BufRead, Read};
            let _ = std::io::stdin().lock().take(4096).read_line(&mut password);
            password = password.trim_end_matches(['\r', '\n']).to_owned();
        }
        let mut s = Self {
            brand_icon: cc.egui_ctx.load_texture(
                "deskora-icon",
                brand_image(include_bytes!("../../assets/deskora-icon.png")),
                egui::TextureOptions::LINEAR,
            ),
            host,
            password,
            prefs,
            port_text,
            listen_text,
            options,
            help,
            show_password: false,
            password_open,
            remember_password: false,
            focus_password: false,
            listening: false,
            screen_since: Instant::now(),
            start_window: None,
            restoring_since: None,
            first_image_at: None,
            prefs_writable: loaded.writable,
            unsaved_since: None,
            error: None,
            notice: loaded.notice,
            session: None,
            texture: None,
            texture_size: [0; 2],
            scaler: cc.gl.as_deref().and_then(Scaler::new),
            cursor_texture: None,
            cursor_size: Vec2::ZERO,
            cursor_hot: Vec2::ZERO,
            reveal: ToolbarReveal::default(),
            fullscreen: false,
            window_watch: WindowWatch::default(),
            remembered: false,
            keyboard: input::RemoteKeyboard::default(),
            wheel: input::RemoteWheel::default(),
            pointer_mask: 0,
            last_pointer: (0, 0),
            remote_focus: false,
            focus_remote: false,
            clipboard: arboard::Clipboard::new().ok(),
            last_clipboard: String::new(),
            last_clipboard_check: Instant::now(),
            clipboard_sequence: None,
            fps_at: Instant::now(),
            fps_frames: 0,
            fps: 0.,
            bell: 0,
            args,
            frames: 0,
            shot_requested: false,
        };
        s.remember_password = s.has_saved_password();
        s
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.frames += 1;
        if self.start_window.is_none() {
            self.start_window = ctx.input(|i| {
                Some((
                    i.viewport().outer_rect?.min,
                    i.viewport().inner_rect?.size(),
                ))
            });
        }
        // Only now are the limits of the graphics card known.
        if self.frames == 1 && self.args.connect.is_some() {
            self.connect(ctx, false);
        }
        self.pump(ctx);
        self.restore_window(ctx);
        if ctx.input_mut(|i| {
            i.consume_key(
                egui::Modifiers::CTRL | egui::Modifiers::ALT | egui::Modifiers::SHIFT,
                egui::Key::F,
            )
        }) {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        let connected = self
            .session
            .as_ref()
            .is_some_and(|s| rfb::lock(&s.state).connected);
        if connected {
            self.remember_session_window(ctx);
            self.desktop(ctx);
        } else {
            self.home(ctx);
        }
        self.dialogs(ctx);
        self.flush_preferences(ctx);
        self.screenshot(ctx);
        if self.session.is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let (Some(scaler), Some(gl)) = (self.scaler.take(), gl) {
            scaler.destroy(gl);
        }
        self.release_input();
        if let Some(s) = self.session.take() {
            s.stop();
        }
        // Another window may have saved in the meantime: write only real changes.
        if self.unsaved_since.is_some() {
            self.save_preferences();
        }
    }
}
