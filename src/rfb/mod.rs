//! Original RFB client. Network/decode work never runs in the UI thread.
mod address;
mod decoder;
mod failure;
mod handshake;
mod jpeg;
mod messages;
mod screen;
mod session;
#[cfg(test)]
mod tests;
mod wire;

pub use address::parse_address;
pub use failure::{Failure, FailureKind};
pub use messages::{cut_text, key, pointer, set_encodings};
pub use session::Session;

use eframe::egui;
use std::collections::VecDeque;

pub const DEFAULT_PORT: u16 = 5900;
pub const LISTEN_PORT: u16 = 5500;
const JPEG_ENCODING_BASE: i32 = -32;
const COMPRESSION_ENCODING_BASE: i32 = -256;

fn level_encoding(base: i32, level: i32) -> Option<i32> {
    (0..=9).contains(&level).then_some(base + level)
}

pub(crate) fn jpeg_encoding(level: i32) -> Option<i32> {
    level_encoding(JPEG_ENCODING_BASE, level)
}

pub(crate) fn compression_encoding(level: i32) -> Option<i32> {
    level_encoding(COMPRESSION_ENCODING_BASE, level)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
/// From the most detailed to the lightest.
pub enum Quality {
    #[default]
    Sharp,
    Balanced,
    Fluid,
}
impl Quality {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sharp => "Nitida",
            Self::Balanced => "Bilanciata",
            Self::Fluid => "Fluida",
        }
    }
    pub fn encodings(self) -> Vec<i32> {
        // Continuous updates (-313) need fences (-312): without them the server cannot measure
        // the network, and the common ones refuse to send more than one update per request.
        let mut a = vec![7, 16, 1, 5, 6, 2, 0, -239, -223, -224, -312, -313];
        // Light compression in every mode: higher levels cost the server much more time than
        // the few bytes they save. JPEG 6 is the lowest level that keeps full color detail,
        // and so readable colored text; 8 is hard to tell from the original.
        let (jpeg, compression) = match self {
            Self::Sharp => (None, 2),
            Self::Balanced => (Some(8), 2),
            Self::Fluid => (Some(6), 1),
        };
        a.extend(jpeg.and_then(jpeg_encoding));
        a.extend(compression_encoding(compression));
        a
    }
    /// The screen already received must be sent again to show the better quality.
    pub fn is_sharper_than(self, other: Self) -> bool {
        (self as u8) < other as u8
    }
}
#[derive(Clone)]
pub struct Options {
    pub host: String,
    pub port: u16,
    pub password: String,
    pub quality: Quality,
    pub shared: bool,
    pub listen: bool,
    pub listen_port: u16,
    pub clipboard: bool,
    /// Longest side of an image the graphics card accepts.
    pub max_side: usize,
}

#[derive(Default)]
pub struct Shared {
    pub status: String,
    pub connected: bool,
    pub failure: Option<Failure>,
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub patches: VecDeque<Patch>,
    pub frames: u64,
    pub received: u64,
    pub encoding: String,
    pub decode_ms: f64,
    pub coalesced_updates: u64,
    pub continuous: bool,
    pub clipboard: Option<String>,
    pub cursor: Option<RemoteCursor>,
    pub bell: u64,
}
pub struct RemoteCursor {
    pub pixels: Vec<u8>,
    pub width: usize,
    pub height: usize,
    pub hot_x: usize,
    pub hot_y: usize,
}
pub struct Patch {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<egui::Color32>,
}
impl Patch {
    pub fn into_image(self) -> egui::ColorImage {
        egui::ColorImage::new([self.w, self.h], self.pixels)
    }
}
pub enum Command {
    Bytes(Vec<u8>),
    Refresh(u16, u16),
    Stop,
}

/// A panic in a session thread is reported as a failure of that session: the state it was
/// updating stays usable, so the interface must not panic in turn.
pub fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
