//! Starting and ending a session, and receiving its updates.
use super::*;

impl App {
    pub(super) fn connect(&mut self, ctx: &egui::Context, listen: bool) {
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
                    self.error = Some(e.into());
                    ctx.memory_mut(|m| m.request_focus(egui::Id::new("remote_address")));
                    return;
                }
            }
        };
        // A computer that calls us is not identified: it never receives a password.
        let mut password = if listen {
            String::new()
        } else {
            self.password.clone()
        };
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
                max_side: ctx.input(|i| i.max_texture_side),
            },
            ctx.clone(),
        ));
    }
    pub(super) fn disconnect(&mut self, ctx: &egui::Context) {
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
    pub(super) fn reset_home(&mut self) {
        self.host.clear();
        self.password_open = false;
        self.show_password = false;
        self.remember_password = false;
        self.options = false;
        self.error = None;
    }
    pub(super) fn pump(&mut self, ctx: &egui::Context) {
        let Some(session) = &self.session else {
            return;
        };
        let (connected, failure, name, w, h, patches, clip, cursor, frames, bell) = {
            let mut s = rfb::lock(&session.state);
            (
                s.connected,
                s.failure.take(),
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
        if let Some(failure) = failure {
            let rejected = failure.kind == rfb::FailureKind::Rejected && !self.listening;
            self.error = Some(failure);
            self.disconnect(ctx);
            if rejected {
                // Also reached with a saved password that is no longer valid: let the user fix it.
                self.open_password(ctx);
            }
            return;
        }
        if connected && !self.remembered {
            self.session_opened(ctx, &name);
        }
        if w > 0 && h > 0 && !patches.is_empty() {
            self.update_screen(ctx, [w, h], patches);
        }
        if let Some(cursor) = cursor {
            self.update_cursor(ctx, &cursor);
        }
        if let Some(value) = clip
            && self.prefs.clipboard
        {
            if let Some(c) = &mut self.clipboard {
                let _ = c.set_text(value.clone());
            }
            self.last_clipboard = value;
        }
        if connected {
            self.send_clipboard();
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
    /// The server accepted the connection: remember the computer and open the session window.
    fn session_opened(&mut self, ctx: &egui::Context, name: &str) {
        self.remembered = true;
        let password = std::mem::take(&mut self.password);
        self.show_password = false;
        if !self.listening
            && let Ok((host, port)) = rfb::parse_address(&self.host, self.prefs.port)
        {
            self.reload_recents();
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
            self.save_recents();
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{name} — Deskora")));
        self.restoring_since = None;
        self.focus_remote = true;
        self.reveal = ToolbarReveal::default();
        // What was copied before the session stays on this computer until it is pasted.
        self.clipboard_sequence = platform::clipboard_sequence();
        self.last_clipboard.clear();
        self.open_session_window(ctx);
        if self.args.options {
            egui::Popup::open_id(ctx, egui::Id::new(session_options::POPUP_ID));
        }
    }
    fn update_screen(&mut self, ctx: &egui::Context, size: [usize; 2], patches: Vec<rfb::Patch>) {
        if self.texture_size != size {
            self.texture = Some(ctx.load_texture(
                "desktop",
                egui::ColorImage::filled(size, Color32::BLACK),
                egui::TextureOptions::LINEAR,
            ));
            self.texture_size = size;
        }
        self.first_image_at.get_or_insert_with(Instant::now);
        if let Some(t) = &mut self.texture {
            for p in patches {
                t.set_partial([p.x, p.y], p.into_image(), egui::TextureOptions::LINEAR);
            }
        }
    }
    fn update_cursor(&mut self, ctx: &egui::Context, cursor: &rfb::RemoteCursor) {
        self.cursor_size = Vec2::new(cursor.width as f32, cursor.height as f32);
        self.cursor_hot = Vec2::new(cursor.hot_x as f32, cursor.hot_y as f32);
        if cursor.width > 0 && cursor.height > 0 {
            self.cursor_texture = Some(ctx.load_texture(
                "remote_cursor",
                egui::ColorImage::from_rgba_unmultiplied(
                    [cursor.width, cursor.height],
                    &cursor.pixels,
                ),
                // It is enlarged or reduced together with the screen.
                egui::TextureOptions::LINEAR,
            ));
        } else {
            self.cursor_texture = None;
        }
    }
    /// Sends the text copied during the session, while the remote screen has the focus.
    fn send_clipboard(&mut self) {
        if !self.prefs.clipboard
            || self.prefs.view_only
            || !self.remote_focus
            || self.last_clipboard_check.elapsed() <= Duration::from_millis(500)
        {
            return;
        }
        self.last_clipboard_check = Instant::now();
        // Reading the clipboard can wait for another program: do it only after a change.
        let sequence = platform::clipboard_sequence();
        if (sequence.is_none() || sequence != self.clipboard_sequence)
            && !platform::clipboard_is_private()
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
}
