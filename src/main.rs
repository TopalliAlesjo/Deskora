#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod desktop;
mod home;
mod input;
mod platform;
mod rfb;
mod session_options;
#[cfg(test)]
mod tests;
mod widgets;
use desktop::DisplayMode;
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use rfb::{DEFAULT_PORT, LISTEN_PORT, Quality, Session};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use widgets::*;

const INK: Color32 = Color32::from_rgb(13, 30, 65);
const MUTED: Color32 = Color32::from_rgb(82, 99, 128);
const ACCENT: Color32 = Color32::from_rgb(0, 74, 204);
const LINE: Color32 = Color32::from_rgb(216, 225, 241);
const BG: Color32 = Color32::from_rgb(246, 248, 252);
const OK: Color32 = Color32::from_rgb(15, 122, 82);
const SOFT: Color32 = Color32::from_rgb(233, 240, 253);

fn brand_image(bytes: &[u8]) -> egui::ColorImage {
    let image = image::load_from_memory(bytes)
        .expect("Deskora brand asset must be a valid PNG")
        .into_rgba8();
    egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    )
}
#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct Recent {
    host: String,
    port: u16,
    /// Password encrypted by Windows for this user; never the plain text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    secret: Option<String>,
}
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Preferences {
    port: u16,
    listen_port: u16,
    quality: Quality,
    view_only: bool,
    clipboard: bool,
    shared: bool,
    wheel_speed: f32,
    recent: Vec<Recent>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            listen_port: LISTEN_PORT,
            quality: Quality::Sharp,
            view_only: false,
            clipboard: true,
            shared: true,
            wheel_speed: 3.,
            recent: vec![],
        }
    }
}
/// The start window keeps this size: panels open inside it, because resizing a native window
/// on every animation frame makes the whole interface stutter.
const HOME_SIZE: [f32; 2] = [480., 740.];
const HOME_MIN_SIZE: [f32; 2] = [420., 320.];
const SESSION_SIZE: [f32; 2] = [1100., 760.];

/// `preferences.json` next to the executable keeps the portable mode working;
/// otherwise preferences live in `%APPDATA%\Deskora`, so the install folder stays clean.
fn config_path() -> PathBuf {
    let portable = std::env::current_exe()
        .unwrap_or_else(|_| PathBuf::from("."))
        .with_file_name("preferences.json");
    if portable.is_file() {
        return portable;
    }
    match std::env::var_os("APPDATA") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir).join("Deskora").join("preferences.json"),
        _ => portable,
    }
}

/// Resizes the window around its center, keeping it on the screen.
fn resize_window(ctx: &egui::Context, size: [f32; 2]) {
    let size = Vec2::from(size);
    let position = ctx.input(|i| {
        let outer = i.viewport().outer_rect?;
        let inner = i.viewport().inner_rect?;
        let decorations = outer.size() - inner.size();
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
#[derive(Default)]
struct Args {
    screenshot: Option<PathBuf>,
    screenshot_size: Option<[f32; 2]>,
    connect: Option<String>,
    port: Option<u16>,
    options: bool,
    help: bool,
    show_password: bool,
    sample_recents: bool,
    password_stdin: bool,
}
impl Args {
    fn read() -> Self {
        let mut s = Self::default();
        let mut a = std::env::args().skip(1);
        while let Some(v) = a.next() {
            match v.as_str() {
                "--screenshot" => s.screenshot = a.next().map(PathBuf::from),
                "--screenshot-size" => {
                    let width = a.next().and_then(|s| s.parse::<f32>().ok());
                    let height = a.next().and_then(|s| s.parse::<f32>().ok());
                    if let (Some(w), Some(h)) = (width, height)
                        && w.is_finite()
                        && h.is_finite()
                        && w >= HOME_MIN_SIZE[0]
                        && h >= HOME_MIN_SIZE[1]
                    {
                        s.screenshot_size = Some([w, h]);
                    }
                }
                "--connect" => s.connect = a.next(),
                "--port" => s.port = a.next().and_then(|s| s.parse().ok()),
                "--show-options" => s.options = true,
                "--show-help" => s.help = true,
                "--show-password" => s.show_password = true,
                "--sample-recents" => s.sample_recents = true,
                "--password-stdin" => s.password_stdin = true,
                _ => {}
            }
        }
        s
    }
}
struct App {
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
    /// Preferences changed and not written yet.
    unsaved_since: Option<Instant>,
    error: Option<String>,
    notice: Option<String>,
    session: Option<Session>,
    texture: Option<egui::TextureHandle>,
    texture_size: [usize; 2],
    cursor_texture: Option<egui::TextureHandle>,
    cursor_size: Vec2,
    cursor_hot: Vec2,
    display_mode: DisplayMode,
    fullscreen: bool,
    remembered: bool,
    keyboard: input::RemoteKeyboard,
    wheel: input::RemoteWheel,
    pointer_mask: u8,
    last_pointer: (u16, u16),
    remote_focus: bool,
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
    fn new(cc: &eframe::CreationContext<'_>, args: Args) -> Self {
        let mut style = (*cc.egui_ctx.style()).clone();
        style.visuals = egui::Visuals::light();
        style.visuals.panel_fill = BG;
        style.visuals.window_fill = Color32::WHITE;
        style.visuals.override_text_color = Some(INK);
        style.visuals.faint_bg_color = SOFT;
        style.visuals.extreme_bg_color = Color32::WHITE;
        style.visuals.hyperlink_color = ACCENT;
        style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, MUTED);
        style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
        style.visuals.widgets.inactive.bg_fill = Color32::WHITE;
        style.visuals.widgets.inactive.weak_bg_fill = Color32::WHITE;
        style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, CONTROL_LINE);
        style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.5_f32, INK);
        style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.5_f32, ACCENT);
        style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, ACCENT);
        style.visuals.widgets.active.bg_stroke = Stroke::new(2.0_f32, ACCENT);
        style.visuals.widgets.active.fg_stroke = Stroke::new(2.0_f32, ACCENT);
        style.visuals.widgets.hovered.weak_bg_fill = SOFT;
        style.visuals.widgets.active.weak_bg_fill = Color32::from_rgb(216, 230, 255);
        style.visuals.selection.bg_fill = Color32::from_rgb(202, 220, 255);
        style.visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
        for v in [
            &mut style.visuals.widgets.inactive,
            &mut style.visuals.widgets.hovered,
            &mut style.visuals.widgets.active,
        ] {
            v.corner_radius = CornerRadius::same(12);
            v.expansion = 0.;
        }
        style.visuals.window_corner_radius = CornerRadius::same(20);
        style.visuals.menu_corner_radius = CornerRadius::same(16);
        style.visuals.window_stroke = Stroke::new(1.0_f32, LINE);
        style.visuals.window_shadow = shadow(50, 40, 12);
        style.visuals.popup_shadow = shadow(40, 28, 8);
        style.animation_time = if platform::animations_enabled() {
            0.2
        } else {
            0.
        };
        style.spacing.item_spacing = Vec2::new(10., 10.);
        style.spacing.button_padding = Vec2::new(12., 8.);
        style.spacing.interact_size = Vec2::new(36., 36.);
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(15.));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(15.));
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(13.));
        cc.egui_ctx.set_style(style);
        if let Ok(font) = std::fs::read("C:/Windows/Fonts/segoeui.ttf") {
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("system".into(), egui::FontData::from_owned(font).into());
            fonts
                .families
                .get_mut(&egui::FontFamily::Proportional)
                .unwrap()
                .insert(0, "system".into());
            let mut emphasis_fonts = fonts.families[&egui::FontFamily::Proportional].clone();
            if let Ok(font) = std::fs::read("C:/Windows/Fonts/seguisb.ttf") {
                fonts
                    .font_data
                    .insert("semibold".into(), egui::FontData::from_owned(font).into());
                emphasis_fonts.insert(0, "semibold".into());
            }
            fonts.families.insert(emphasis_family(), emphasis_fonts);
            cc.egui_ctx.set_fonts(fonts);
        } else {
            let mut fonts = egui::FontDefinitions::default();
            fonts.families.insert(
                emphasis_family(),
                fonts.families[&egui::FontFamily::Proportional].clone(),
            );
            cc.egui_ctx.set_fonts(fonts);
        }
        let mut prefs: Preferences = if args.screenshot.is_none() {
            std::fs::read(config_path())
                .ok()
                .and_then(|s| serde_json::from_slice(&s).ok())
                .unwrap_or_default()
        } else {
            Preferences::default()
        };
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
                brand_image(include_bytes!("../assets/deskora-icon.png")),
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
            unsaved_since: None,
            error: None,
            notice: None,
            session: None,
            texture: None,
            texture_size: [0; 2],
            cursor_texture: None,
            cursor_size: Vec2::ZERO,
            cursor_hot: Vec2::ZERO,
            display_mode: DisplayMode::Fill,
            fullscreen: false,
            remembered: false,
            keyboard: input::RemoteKeyboard::default(),
            wheel: input::RemoteWheel::default(),
            pointer_mask: 0,
            last_pointer: (0, 0),
            remote_focus: false,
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
        if auto {
            s.connect(&cc.egui_ctx, false);
        }
        s
    }
    /// The recent computer matching the address in the form.
    fn current_recent(&mut self) -> Option<&mut Recent> {
        let port = self.port_text.parse().unwrap_or(self.prefs.port);
        let (host, port) = rfb::parse_address(&self.host, port).ok()?;
        self.prefs
            .recent
            .iter_mut()
            .find(|r| r.host == host && r.port == port)
    }
    fn has_saved_password(&mut self) -> bool {
        self.current_recent().is_some_and(|r| r.secret.is_some())
    }
    fn forget_password(&mut self) {
        if let Some(recent) = self.current_recent()
            && recent.secret.take().is_some()
        {
            self.save_preferences();
        }
    }
    /// Writes the preferences once the user stops changing them, not on every frame of a drag.
    fn save_later(&mut self) {
        self.unsaved_since = Some(Instant::now());
    }
    fn flush_preferences(&mut self, ctx: &egui::Context) {
        const DELAY: Duration = Duration::from_millis(400);
        if let Some(since) = self.unsaved_since {
            match DELAY.checked_sub(since.elapsed()) {
                Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
                _ => self.save_preferences(),
            }
        }
    }
    fn save_preferences(&mut self) {
        self.unsaved_since = None;
        if let Ok(port) = self.port_text.parse::<u16>()
            && port > 0
        {
            self.prefs.port = port;
        }
        if let Ok(port) = self.listen_text.parse::<u16>()
            && port > 0
        {
            self.prefs.listen_port = port;
        }
        if self.args.screenshot.is_some() {
            return;
        }
        let path = config_path();
        let saved = serde_json::to_vec_pretty(&self.prefs)
            .map_err(|e| e.to_string())
            .and_then(|a| {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                std::fs::write(&path, a).map_err(|e| e.to_string())
            });
        if saved.is_err() {
            self.notice = Some(format!(
                "Preferenze non salvate: impossibile scrivere {}.",
                path.display()
            ));
        }
    }
    fn connect(&mut self, ctx: &egui::Context, listen: bool) {
        self.error = None;
        let p = match self.port_text.parse::<u16>().ok().filter(|p| *p != 0) {
            Some(p) => p,
            None => {
                self.error = Some("La porta deve essere tra 1 e 65535.".into());
                self.options = true;
                return;
            }
        };
        let lp = match self.listen_text.parse::<u16>().ok().filter(|p| *p != 0) {
            Some(p) => p,
            None => {
                self.error = Some("Controlla la porta di ascolto.".into());
                return;
            }
        };
        let (host, port) = if listen {
            (String::new(), p)
        } else {
            match rfb::parse_address(&self.host, p) {
                Ok(v) => v,
                Err(e) => {
                    self.error = Some(e);
                    ctx.memory_mut(|m| m.request_focus(egui::Id::new("remote_address")));
                    return;
                }
            }
        };
        let mut password = self.password.clone();
        // A computer that calls us is not identified: never answer it with a saved password.
        if !listen
            && self.remember_password
            && password.is_empty()
            && let Some(secret) = self.current_recent().and_then(|r| r.secret.clone())
        {
            match platform::unprotect(&secret, &host, port) {
                Some(saved) => password = saved,
                None => {
                    self.forget_password();
                    self.error = Some(
                        "La password salvata non è leggibile da questo account Windows. Inseriscila di nuovo."
                            .into(),
                    );
                    self.open_password(ctx);
                    return;
                }
            }
        }
        self.listening = listen;
        self.prefs.port = p;
        self.prefs.listen_port = lp;
        self.save_preferences();
        self.texture = None;
        self.first_image_at = None;
        self.cursor_texture = None;
        self.texture_size = [0; 2];
        self.remembered = false;
        self.remote_focus = false;
        self.fps_at = Instant::now();
        self.fps_frames = 0;
        self.fps = 0.;
        self.bell = 0;
        self.session = Some(Session::start(
            rfb::Options {
                host,
                port,
                password,
                quality: self.prefs.quality,
                shared: self.prefs.shared,
                listen,
                listen_port: lp,
                clipboard: self.prefs.clipboard,
            },
            ctx.clone(),
        ));
    }
    fn disconnect(&mut self, ctx: &egui::Context) {
        self.release_input();
        if let Some(s) = self.session.take() {
            s.stop();
        }
        self.texture = None;
        self.first_image_at = None;
        self.cursor_texture = None;
        self.remote_focus = false;
        self.password.clear();
        if self.fullscreen {
            self.fullscreen = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Title("Deskora".into()));
        self.screen_since = Instant::now();
        // Only a session that really started has enlarged the window.
        if self.remembered {
            self.remembered = false;
            self.restoring_since = Some(Instant::now());
            ctx.request_repaint();
        }
    }
    /// Empties the form, as when the application starts.
    fn reset_home(&mut self) {
        self.host.clear();
        self.password_open = false;
        self.show_password = false;
        self.remember_password = false;
        self.options = false;
        self.error = None;
    }
    /// Brings the window back to its startup size and position. Leaving full screen takes
    /// Windows a few frames and then restores the old size, so check until it is really done.
    fn restore_window(&mut self, ctx: &egui::Context) {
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
    fn release_input(&mut self) {
        self.wheel.reset();
        let mut releases = self.keyboard.release().concat();
        if let Some(s) = &self.session {
            releases.extend(rfb::pointer(self.last_pointer.0, self.last_pointer.1, 0));
            s.send(releases);
        }
        self.pointer_mask = 0;
    }
    fn pump(&mut self, ctx: &egui::Context) {
        let Some(session) = &self.session else {
            return;
        };
        let (connected, failed, status, name, w, h, patches, clip, cursor, frames, bell) = {
            let mut s = session.state.lock().unwrap();
            (
                s.connected,
                s.failed,
                s.status.clone(),
                s.name.clone(),
                s.width,
                s.height,
                s.patches.drain(..).collect::<Vec<_>>(),
                s.clipboard.take(),
                s.cursor.take(),
                s.frames,
                s.bell,
            )
        };
        if failed {
            let rejected = status.starts_with("Accesso rifiutato.") && !self.listening;
            self.error = Some(status);
            self.disconnect(ctx);
            if rejected {
                // Also reached with a saved password that is no longer valid: let the user fix it.
                self.open_password(ctx);
            }
            return;
        }
        if connected && !self.remembered {
            self.remembered = true;
            let password = std::mem::take(&mut self.password);
            self.show_password = false;
            if !self.listening
                && let Ok((host, port)) = rfb::parse_address(&self.host, self.prefs.port)
            {
                // Saved only now, after the server accepted it.
                let secret = if !self.remember_password {
                    None
                } else if password.is_empty() {
                    self.current_recent().and_then(|r| r.secret.clone())
                } else {
                    let secret = platform::protect(&password, &host, port);
                    if secret.is_none() {
                        self.notice =
                            Some("Password non salvata: Windows non è riuscito a cifrarla.".into());
                    }
                    secret
                };
                self.prefs
                    .recent
                    .retain(|r| r.host != host || r.port != port);
                self.prefs.recent.insert(0, Recent { host, port, secret });
                self.prefs.recent.truncate(5);
                self.save_preferences();
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{name} — Deskora")));
            self.restoring_since = None;
            let size = if self.args.screenshot.is_some() {
                self.args.screenshot_size.unwrap_or(SESSION_SIZE)
            } else {
                SESSION_SIZE
            };
            resize_window(ctx, size);
            if self.args.options {
                egui::Popup::open_id(ctx, egui::Id::new(session_options::POPUP_ID));
            }
        }
        if w > 0 && h > 0 && !patches.is_empty() {
            if self.texture_size != [w, h] {
                self.texture = Some(ctx.load_texture(
                    "desktop",
                    egui::ColorImage::filled([w, h], Color32::BLACK),
                    egui::TextureOptions::LINEAR,
                ));
                self.texture_size = [w, h];
            }
            self.first_image_at.get_or_insert_with(Instant::now);
            if let Some(t) = &mut self.texture {
                for p in patches {
                    t.set_partial([p.x, p.y], p.into_image(), egui::TextureOptions::LINEAR);
                }
            }
        }
        if let Some(cursor) = cursor {
            self.cursor_size = Vec2::new(cursor.width as f32, cursor.height as f32);
            self.cursor_hot = Vec2::new(cursor.hot_x as f32, cursor.hot_y as f32);
            if cursor.width > 0 && cursor.height > 0 {
                self.cursor_texture = Some(ctx.load_texture(
                    "remote_cursor",
                    egui::ColorImage::from_rgba_unmultiplied(
                        [cursor.width, cursor.height],
                        &cursor.pixels,
                    ),
                    egui::TextureOptions::NEAREST,
                ));
            } else {
                self.cursor_texture = None;
            }
        }
        if let Some(value) = clip
            && self.prefs.clipboard
        {
            if let Some(c) = &mut self.clipboard {
                let _ = c.set_text(value.clone());
            }
            self.last_clipboard = value;
        }
        if connected
            && self.prefs.clipboard
            && self.remote_focus
            && self.last_clipboard_check.elapsed() > Duration::from_millis(500)
        {
            self.last_clipboard_check = Instant::now();
            // Reading the clipboard can wait for another program: do it only after a change.
            let sequence = platform::clipboard_sequence();
            if (sequence.is_none() || sequence != self.clipboard_sequence)
                && let Some(c) = &mut self.clipboard
                && let Ok(value) = c.get_text()
                && value != self.last_clipboard
                && value.len() <= 1_048_576
            {
                self.last_clipboard = value.clone();
                if let Some(s) = &self.session {
                    s.send(rfb::cut_text(&value));
                }
            }
            self.clipboard_sequence = sequence;
        }
        if bell > self.bell {
            self.bell = bell;
            self.notice = Some("Il computer remoto ha inviato un avviso.".into());
        }
        if self.fps_at.elapsed().as_secs_f64() >= 1. {
            self.fps = (frames - self.fps_frames) as f64 / self.fps_at.elapsed().as_secs_f64();
            self.fps_frames = frames;
            self.fps_at = Instant::now();
        }
    }
    fn remote_input(&mut self, ctx: &egui::Context, response: &egui::Response, w: usize, h: usize) {
        let Some(s) = &self.session else {
            return;
        };
        let events = ctx.input(|i| i.events.clone());
        let hovered = response.hovered();
        if self.remote_focus {
            ctx.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
        }
        let position = |p: egui::Pos2| -> (u16, u16) {
            (
                ((p.x - response.rect.left()) / response.rect.width() * w as f32)
                    .clamp(0., w.saturating_sub(1) as f32) as u16,
                ((p.y - response.rect.top()) / response.rect.height() * h as f32)
                    .clamp(0., h.saturating_sub(1) as f32) as u16,
            )
        };
        let mut outbound = Vec::new();
        if self.remote_focus {
            let current = ctx.input(|i| i.modifiers);
            for packet in self
                .keyboard
                .translate(&events, current, self.prefs.clipboard)
            {
                outbound.extend(packet);
            }
        }
        let mut pending_move = None;
        for event in events {
            if !matches!(event, egui::Event::PointerMoved(_))
                && let Some((x, y)) = pending_move.take()
            {
                outbound.extend(rfb::pointer(x, y, self.pointer_mask));
            }
            match event {
                egui::Event::PointerMoved(p) if hovered || self.pointer_mask != 0 => {
                    let (x, y) = position(p);
                    self.last_pointer = (x, y);
                    pending_move = Some((x, y));
                }
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    ..
                } if hovered || self.pointer_mask != 0 => {
                    let bit = match button {
                        egui::PointerButton::Primary => 1,
                        egui::PointerButton::Middle => 2,
                        egui::PointerButton::Secondary => 4,
                        _ => 0,
                    };
                    if pressed {
                        self.pointer_mask |= bit;
                    } else {
                        self.pointer_mask &= !bit;
                    }
                    let (x, y) = position(pos);
                    self.last_pointer = (x, y);
                    outbound.extend(rfb::pointer(x, y, self.pointer_mask));
                }
                egui::Event::MouseWheel { unit, delta, .. } if hovered => {
                    if let Some(p) = ctx.pointer_hover_pos() {
                        self.last_pointer = position(p);
                    }
                    let bytes = self.wheel.translate(
                        (unit, delta),
                        response.rect.size(),
                        self.prefs.wheel_speed,
                        self.last_pointer,
                        self.pointer_mask,
                    );
                    outbound.extend(bytes);
                }
                _ => {}
            }
        }
        if let Some((x, y)) = pending_move {
            outbound.extend(rfb::pointer(x, y, self.pointer_mask));
        }
        if !outbound.is_empty() {
            s.send(outbound);
        }
    }
    fn dialogs(&mut self, ctx: &egui::Context) {
        if self.help {
            let help = egui::Modal::new(egui::Id::new("connection_help"))
                .backdrop_color(Color32::from_black_alpha(45))
                .frame(
                    egui::Frame::new()
                        .fill(Color32::WHITE)
                        .corner_radius(24)
                        .shadow(shadow(60, 48, 16))
                        .inner_margin(26),
                )
                .show(ctx, |ui| {
                    ui.set_width(344.);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Image::new(&self.brand_icon)
                                .fit_to_exact_size(Vec2::splat(32.))
                                .alt_text("Icona Deskora"),
                        );
                        ui.label(emphasis("Deskora", 20.));
                    });
                    ui.add_space(8.);
                    ui.label(emphasis("Come collegarti", 23.));
                    ui.add_space(12.);
                    ui.label(emphasis("Sul computer remoto", 15.));
                    ui.label("Avvia un server VNC e tieni pronti indirizzo e password.");
                    ui.add_space(6.);
                    ui.label(emphasis("In questa finestra", 15.));
                    ui.label("Inserisci l’indirizzo e la password, poi premi Connetti.");
                    ui.add_space(6.);
                    ui.separator();
                    ui.label(
                        RichText::new(
                            "Usa una rete fidata o una VPN: VNC classico non cifra la connessione.",
                        )
                        .size(13.)
                        .color(MUTED),
                    );
                    egui::CollapsingHeader::new("Porte e scorciatoie").show(ui, |ui| {
                        ui.label("Porta standard: 5900. Puoi cambiarla in Opzioni.");
                        ui.label("Ctrl+Alt+Maiusc+F: attiva o chiude lo schermo intero.");
                    });
                    ui.add_space(8.);
                    if primary(ui, "Ho capito", ui.available_width()).clicked() {
                        ui.close();
                    }
                });
            if help.should_close() {
                self.help = false;
            }
        }
        if let Some(notice) = self.notice.clone() {
            egui::Area::new("notice".into())
                .anchor(egui::Align2::CENTER_BOTTOM, [0., -48.])
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(Color32::WHITE)
                        .corner_radius(16)
                        .shadow(shadow(60, 32, 10))
                        .inner_margin(14)
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(notice);
                                if quiet_button(ui, "Chiudi", ACCENT).clicked() {
                                    self.notice = None;
                                }
                            });
                        });
                });
        }
    }
    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.args.screenshot.clone() else {
            return;
        };
        for event in ctx.input(|i| i.events.clone()) {
            if let egui::Event::Screenshot { image, .. } = event {
                let mut rgba = Vec::with_capacity(image.pixels.len() * 4);
                for pixel in &image.pixels {
                    rgba.extend_from_slice(&pixel.to_array());
                }
                if let Some(parent) = path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    let _ = std::fs::create_dir_all(parent);
                }
                match image::save_buffer(
                    &path,
                    &rgba,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                ) {
                    Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    Err(e) => {
                        eprintln!("Screenshot: {e}");
                        std::process::exit(2);
                    }
                }
            }
        }
        let ready = self.args.connect.is_none() || self.texture.is_some() || self.error.is_some();
        let visible = ctx.input(|i| {
            i.viewport().minimized != Some(true)
                && i.viewport().inner_rect.is_none_or(|r| r.is_positive())
        });
        if self.frames >= 120 && ready && visible && !self.shot_requested {
            self.shot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        ctx.request_repaint_after(Duration::from_millis(16));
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
            .is_some_and(|s| s.state.lock().unwrap().connected);
        if connected {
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
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.release_input();
        if let Some(s) = self.session.take() {
            s.stop();
        }
        self.save_preferences();
    }
}
fn keysym(k: egui::Key, m: egui::Modifiers) -> Option<u32> {
    use egui::Key::*;
    Some(match k {
        ArrowLeft => 0xff51,
        ArrowUp => 0xff52,
        ArrowRight => 0xff53,
        ArrowDown => 0xff54,
        Escape => 0xff1b,
        Tab => 0xff09,
        Backspace => 0xff08,
        Enter => 0xff0d,
        Insert => 0xff63,
        Delete => 0xffff,
        Home => 0xff50,
        End => 0xff57,
        PageUp => 0xff55,
        PageDown => 0xff56,
        F1 => 0xffbe,
        F2 => 0xffbf,
        F3 => 0xffc0,
        F4 => 0xffc1,
        F5 => 0xffc2,
        F6 => 0xffc3,
        F7 => 0xffc4,
        F8 => 0xffc5,
        F9 => 0xffc6,
        F10 => 0xffc7,
        F11 => 0xffc8,
        F12 => 0xffc9,
        _ => {
            if m.ctrl || m.alt || m.command {
                let name = k.name();
                if name.len() == 1 {
                    name.as_bytes()[0].to_ascii_lowercase() as u32
                } else {
                    return None;
                }
            } else {
                return None;
            }
        }
    })
}
fn main() -> eframe::Result {
    let args = Args::read();
    let size = if args.screenshot.is_some() {
        args.screenshot_size.unwrap_or(HOME_SIZE)
    } else {
        HOME_SIZE
    };
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/deskora-icon.png"))
        .expect("Deskora window icon must be a valid PNG");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(size)
            .with_min_inner_size(HOME_MIN_SIZE)
            .with_title("Deskora")
            .with_app_id("Deskora")
            .with_icon(icon),
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Deskora",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, args)))),
    )
}
