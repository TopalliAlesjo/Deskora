//! Messages from the viewer to the server.
use super::Quality;

pub fn set_encodings(quality: Quality) -> Vec<u8> {
    let enc = quality.encodings();
    let mut msg = vec![2, 0];
    msg.extend_from_slice(&(enc.len() as u16).to_be_bytes());
    for e in enc {
        msg.extend_from_slice(&e.to_be_bytes());
    }
    msg
}
pub fn request(w: u16, h: u16, incremental: bool) -> Vec<u8> {
    let mut a = vec![3, u8::from(incremental), 0, 0, 0, 0];
    a.extend(w.to_be_bytes());
    a.extend(h.to_be_bytes());
    a
}
pub(super) fn continuous_updates(w: u16, h: u16) -> Vec<u8> {
    let mut message = vec![150, 1, 0, 0, 0, 0];
    message.extend(w.to_be_bytes());
    message.extend(h.to_be_bytes());
    message
}
/// The answer to a fence, when the server asks for one. Messages are handled one at a time and in
/// order, so the two ordering rules (1 and 2) are always respected; other flags are not known.
pub(super) fn fence(flags: u32, payload: &[u8]) -> Option<Vec<u8>> {
    const REQUEST: u32 = 1 << 31;
    if flags & REQUEST == 0 || payload.len() > 64 {
        return None;
    }
    let mut message = vec![248, 0, 0, 0];
    message.extend((flags & 3).to_be_bytes());
    message.push(payload.len() as u8);
    message.extend(payload);
    Some(message)
}
pub fn key(symbol: u32, down: bool) -> Vec<u8> {
    let mut a = vec![4, u8::from(down), 0, 0];
    a.extend(symbol.to_be_bytes());
    a
}
pub fn pointer(x: u16, y: u16, mask: u8) -> Vec<u8> {
    let mut a = vec![5, mask];
    a.extend(x.to_be_bytes());
    a.extend(y.to_be_bytes());
    a
}
pub fn cut_text(value: &str) -> Vec<u8> {
    // RFB separates lines with a line feed only.
    let data: Vec<u8> = value
        .replace("\r\n", "\n")
        .chars()
        .take(1_048_576)
        .map(|c| if c as u32 <= 255 { c as u8 } else { b'?' })
        .collect();
    let mut a = vec![6, 0, 0, 0];
    a.extend((data.len() as u32).to_be_bytes());
    a.extend(data);
    a
}
