//! Bounded reads: sizes sent by the server are never trusted.
use std::io::{self, Read};

pub(super) const MAX_PIXELS: usize = 33_554_432;
pub(super) const MAX_PAYLOAD: usize = 128 * 1024 * 1024;
pub(super) fn err(s: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s)
}
/// The server exceeding the graphics card's limit would otherwise crash the interface.
pub(super) fn check_screen(w: usize, h: usize, max_side: usize) -> io::Result<()> {
    if w == 0 || h == 0 {
        return Err(err("Dimensioni dello schermo non valide"));
    }
    if w > max_side || h > max_side || w * h > MAX_PIXELS {
        return Err(err(&format!(
            "Lo schermo remoto è troppo grande per questo computer ({w} × {h})."
        )));
    }
    Ok(())
}
/// Server text shown in the interface: one line, without control characters.
pub(super) fn shown(text: &str, max: usize) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}
pub(super) fn u8r(r: &mut impl Read) -> io::Result<u8> {
    let mut a = [0];
    r.read_exact(&mut a)?;
    Ok(a[0])
}
pub(super) fn u16r(r: &mut impl Read) -> io::Result<u16> {
    let mut a = [0; 2];
    r.read_exact(&mut a)?;
    Ok(u16::from_be_bytes(a))
}
pub(super) fn u32r(r: &mut impl Read) -> io::Result<u32> {
    let mut a = [0; 4];
    r.read_exact(&mut a)?;
    Ok(u32::from_be_bytes(a))
}
pub(super) fn bytes(r: &mut impl Read, n: usize) -> io::Result<Vec<u8>> {
    if n > MAX_PAYLOAD {
        return Err(err("Messaggio troppo grande"));
    }
    let mut a = vec![0; n];
    r.read_exact(&mut a)?;
    Ok(a)
}
/// Like `bytes`, in a buffer that is kept for the next message.
pub(super) fn read_into<'a>(
    r: &mut impl Read,
    n: usize,
    buffer: &'a mut Vec<u8>,
) -> io::Result<&'a [u8]> {
    if n > MAX_PAYLOAD {
        return Err(err("Messaggio troppo grande"));
    }
    if buffer.len() < n {
        buffer.resize(n, 0);
    }
    r.read_exact(&mut buffer[..n])?;
    Ok(&buffer[..n])
}
pub(super) fn text(r: &mut impl Read) -> io::Result<String> {
    let n = u32r(r)? as usize;
    if n > 1_048_576 {
        return Err(err("Testo troppo lungo"));
    }
    Ok(String::from_utf8_lossy(&bytes(r, n)?).into_owned())
}
pub(super) fn compact(r: &mut impl Read) -> io::Result<usize> {
    let a = u8r(r)?;
    let mut n = (a & 127) as usize;
    if a & 128 != 0 {
        let b = u8r(r)?;
        n |= ((b & 127) as usize) << 7;
        if b & 128 != 0 {
            n |= (u8r(r)? as usize) << 14;
        }
    }
    Ok(n)
}
