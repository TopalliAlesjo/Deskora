//! Preferences and saved passwords.
use super::*;

impl App {
    /// The recent computer matching the address in the form.
    pub(super) fn current_recent(&mut self) -> Option<&mut Recent> {
        let port = self.port_text.parse().unwrap_or(self.prefs.port);
        let (host, port) = rfb::parse_address(&self.host, port).ok()?;
        self.prefs
            .recent
            .iter_mut()
            .find(|r| r.host == host && r.port == port)
    }
    pub(super) fn has_saved_password(&mut self) -> bool {
        self.current_recent().is_some_and(|r| r.secret.is_some())
    }
    pub(super) fn forget_password(&mut self) {
        self.reload_recents();
        if let Some(recent) = self.current_recent()
            && recent.secret.take().is_some()
        {
            self.save_recents();
        }
    }
    /// Writes the preferences once the user stops changing them, not on every frame of a drag.
    pub(super) fn save_later(&mut self) {
        self.unsaved_since = Some(Instant::now());
    }
    pub(super) fn flush_preferences(&mut self, ctx: &egui::Context) {
        const DELAY: Duration = Duration::from_millis(400);
        if let Some(since) = self.unsaved_since {
            match DELAY.checked_sub(since.elapsed()) {
                Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
                _ => self.save_preferences(),
            }
        }
    }
    /// Another window may have added or forgotten computers: call it before changing them.
    pub(super) fn reload_recents(&mut self) {
        if self.prefs_writable
            && let Some(recent) = Preferences::saved_recents()
        {
            self.prefs.recent = recent;
        }
    }
    /// Saves the options, keeping the recent computers that are on disk.
    pub(super) fn save_preferences(&mut self) {
        self.reload_recents();
        self.save_recents();
    }
    /// Saves everything, including changes to the recent computers.
    pub(super) fn save_recents(&mut self) {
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
        if !self.prefs_writable {
            return;
        }
        if let Err(path) = self.prefs.save() {
            self.notice = Some(format!(
                "Preferenze non salvate: impossibile scrivere {}.",
                path.display()
            ));
        }
    }
}
