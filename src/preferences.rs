//! Preferences file: options, recent computers and the last window.
use crate::{
    rfb::{DEFAULT_PORT, LISTEN_PORT, Quality},
    session_window::{DisplayMode, SessionWindow},
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Recent {
    pub host: String,
    pub port: u16,
    /// Password encrypted by Windows for this user; never the plain text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
}
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub port: u16,
    pub listen_port: u16,
    pub quality: Quality,
    pub view_only: bool,
    pub clipboard: bool,
    pub shared: bool,
    pub wheel_speed: f32,
    pub session_window: SessionWindow,
    pub display_mode: DisplayMode,
    pub recent: Vec<Recent>,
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
            session_window: SessionWindow::default(),
            display_mode: DisplayMode::Fill,
            recent: vec![],
        }
    }
}
/// Preferences read from disk, and what the user should know about them.
pub struct Loaded {
    pub prefs: Preferences,
    pub notice: Option<String>,
    /// False when writing would destroy a file that could not be read or copied.
    pub writable: bool,
}
impl Preferences {
    pub fn load() -> Loaded {
        Self::load_from(&config_path())
    }
    fn load_from(path: &Path) -> Loaded {
        let loaded = |prefs, notice: Option<String>, writable| Loaded {
            prefs,
            notice,
            writable,
        };
        let data = match std::fs::read(path) {
            Ok(data) => data,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return loaded(Self::default(), None, true);
            }
            Err(e) => {
                let notice = format!(
                    "Preferenze non leggibili: le modifiche non verranno salvate. {}: {e}",
                    path.display()
                );
                return loaded(Self::default(), Some(notice), false);
            }
        };
        let (prefs, intact) = Self::recover(&data);
        if intact {
            return loaded(prefs, None, true);
        }
        let copy = path.with_file_name("preferences.damaged.json");
        match std::fs::copy(path, &copy) {
            Ok(_) => {
                let notice = format!(
                    "Alcune preferenze erano danneggiate e sono state ripristinate. Copia originale: {}",
                    copy.display()
                );
                loaded(prefs, Some(notice), true)
            }
            Err(_) => {
                let notice =
                    "Preferenze danneggiate: le modifiche non verranno salvate, per non perdere il file."
                        .to_owned();
                loaded(prefs, Some(notice), false)
            }
        }
    }
    /// The recent computers now on disk, if the file is there and intact.
    pub fn saved_recents() -> Option<Vec<Recent>> {
        Self::recents_in(&config_path())
    }
    fn recents_in(path: &Path) -> Option<Vec<Recent>> {
        let (prefs, intact) = Self::recover(&std::fs::read(path).ok()?);
        intact.then_some(prefs.recent)
    }
    /// Keeps every readable value; the flag is false when something had to be discarded.
    /// An empty file is valid: it selects the portable mode.
    fn recover(data: &[u8]) -> (Self, bool) {
        let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
        if data.trim_ascii().is_empty() {
            return (Self::default(), true);
        }
        if let Ok(prefs) = serde_json::from_slice(data) {
            return (prefs, true);
        }
        let Ok(Value::Object(saved)) = serde_json::from_slice(data) else {
            return (Self::default(), false);
        };
        let mut good = Map::new();
        for (key, mut value) in saved {
            if key == "recent"
                && let Value::Array(items) = &mut value
            {
                items.retain(|item| Recent::deserialize(item).is_ok());
            }
            good.insert(key.clone(), value);
            if Self::deserialize(&Value::Object(good.clone())).is_err() {
                good.remove(&key);
            }
        }
        (
            Self::deserialize(&Value::Object(good)).unwrap_or_default(),
            false,
        )
    }
    /// On failure returns the path that could not be written.
    pub fn save(&self) -> Result<(), PathBuf> {
        let path = config_path();
        self.save_to(&path).map_err(|_| path)
    }
    /// Writes a new file and then swaps it in: an interruption never leaves half a file.
    fn save_to(&self, path: &Path) -> std::io::Result<()> {
        let data = serde_json::to_vec_pretty(self)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        let written = std::fs::File::create(&temporary)
            .and_then(|mut file| {
                file.write_all(&data)?;
                file.sync_all()
            })
            .and_then(|()| std::fs::rename(&temporary, path));
        if written.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        written
    }
}

/// Where the details of a fatal error are written.
pub fn crash_log_path() -> PathBuf {
    config_path().with_file_name("crash.log")
}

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

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own, removed at the end of the test.
    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("deskora-test-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn unreadable_values_do_not_lose_the_others() {
        let folder = Folder::new("damaged");
        let path = folder.0.join("preferences.json");
        let damaged = r#"{"quality":"Altro","port":5901,"recent":[
            {"host":"10.0.0.9","port":5900,"secret":"00ff"},{"host":7}]}"#;
        std::fs::write(&path, damaged).unwrap();
        let loaded = Preferences::load_from(&path);
        assert!(loaded.writable && loaded.notice.is_some());
        assert_eq!(loaded.prefs.port, 5901);
        assert_eq!(loaded.prefs.quality, Quality::Sharp);
        assert_eq!(loaded.prefs.recent.len(), 1);
        assert_eq!(loaded.prefs.recent[0].secret.as_deref(), Some("00ff"));
        let copy = folder.0.join("preferences.damaged.json");
        assert_eq!(std::fs::read_to_string(copy).unwrap(), damaged);

        std::fs::write(&path, "{\"port\": 59").unwrap();
        let loaded = Preferences::load_from(&path);
        assert!(loaded.writable && loaded.notice.is_some());
        assert_eq!(loaded.prefs.port, DEFAULT_PORT);
    }
    #[test]
    fn saving_replaces_the_file_and_leaves_nothing_behind() {
        let folder = Folder::new("saved");
        let path = folder.0.join("sub").join("preferences.json");
        let mut prefs = Preferences::default();
        for port in [5901, 5902] {
            prefs.port = port;
            prefs.save_to(&path).unwrap();
            let loaded = Preferences::load_from(&path);
            assert!(loaded.notice.is_none());
            assert_eq!(loaded.prefs.port, port);
        }
        prefs.recent.push(Recent {
            host: "10.0.0.2".into(),
            port: 5900,
            secret: None,
        });
        prefs.save_to(&path).unwrap();
        assert_eq!(Preferences::recents_in(&path).unwrap()[0].host, "10.0.0.2");
        let files = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(files, 1);
    }
    #[test]
    fn missing_or_empty_files_are_normal_and_unreadable_ones_are_never_overwritten() {
        let folder = Folder::new("empty");
        let path = folder.0.join("preferences.json");
        assert!(Preferences::load_from(&path).notice.is_none());
        for content in ["", "\r\n", "\u{feff}{}"] {
            std::fs::write(&path, content).unwrap();
            let loaded = Preferences::load_from(&path);
            assert!(loaded.notice.is_none() && loaded.writable);
        }
        // A folder in place of the file cannot be read.
        let loaded = Preferences::load_from(&folder.0);
        assert!(loaded.notice.is_some() && !loaded.writable);
    }
}
