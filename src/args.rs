//! Command line, used by the screenshot and connection checks.
use crate::session_window::HOME_MIN_SIZE;
use std::path::PathBuf;

#[derive(Default)]
pub struct Args {
    pub screenshot: Option<PathBuf>,
    pub screenshot_size: Option<[f32; 2]>,
    pub connect: Option<String>,
    pub port: Option<u16>,
    pub options: bool,
    pub help: bool,
    pub show_password: bool,
    pub sample_recents: bool,
    pub password_stdin: bool,
}
impl Args {
    pub fn read() -> Self {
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
