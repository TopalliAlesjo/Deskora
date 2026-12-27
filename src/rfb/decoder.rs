//! Server messages and screen encodings.
use super::{
    Command, RemoteCursor, Shared,
    jpeg::JpegQueue,
    lock,
    messages::{continuous_updates, fence, request},
    screen::{Area, Dirty, Screen},
    wire::*,
};
use eframe::egui::{self, Color32};
use flate2::{Decompress, FlushDecompress, Status};
use std::{
    io::{self, Read},
    sync::{Arc, Mutex, mpsc::Sender},
    time::{Duration, Instant},
};

/// A slow update is shown while it arrives, this often.
const PARTIAL_UPDATE: Duration = Duration::from_millis(100);
/// Undelivered patches kept as they are before joining them all.
const MAX_PENDING: usize = 32;

pub struct Decoder {
    pub(super) screen: Screen,
    jpeg: JpegQueue,
    tight: [Decompress; 4],
    zlib: Decompress,
    zrle: Decompress,
    /// Reused by every rectangle: large buffers are expensive to allocate.
    packed: Vec<u8>,
    data: Vec<u8>,
    received: u64,
    continuous: bool,
    continuous_supported: bool,
    max_side: usize,
}

/// Decompresses one block of a stream that continues in the next rectangle. The input is
/// always consumed to the end, even after the last pixel.
fn inflate<'a>(
    stream: &mut Decompress,
    input: &[u8],
    output: &'a mut Vec<u8>,
    max: usize,
) -> io::Result<&'a [u8]> {
    let (mut used, mut size) = (0, 0);
    let mut extra = [0; 64];
    loop {
        if size == output.len() && size < max {
            output.resize((size * 2).max(65_536).min(max), 0);
        }
        let end = output.len().min(max);
        let target = if size < end {
            &mut output[size..end]
        } else {
            &mut extra[..]
        };
        let room = target.len();
        let before = (stream.total_in(), stream.total_out());
        let status = stream
            .decompress(&input[used..], target, FlushDecompress::Sync)
            .map_err(|_| err("Dati compressi non validi"))?;
        let read = (stream.total_in() - before.0) as usize;
        let written = (stream.total_out() - before.1) as usize;
        used += read;
        size += written;
        if size > max {
            return Err(err("Dati decompressi troppo grandi"));
        }
        if status == Status::StreamEnd || (used == input.len() && written < room) {
            return Ok(&output[..size]);
        }
        if read == 0 && written == 0 {
            return Err(err("Flusso compresso incompleto"));
        }
    }
}

/// 32-bit pixels as requested in the handshake: blue, green, red, unused.
fn bgrx(p: &[u8; 4]) -> Color32 {
    Color32::from_rgb(p[2], p[1], p[0])
}
fn bgr(p: &[u8; 3]) -> Color32 {
    Color32::from_rgb(p[2], p[1], p[0])
}
fn rgb(p: &[u8; 3]) -> Color32 {
    Color32::from_rgb(p[0], p[1], p[2])
}
fn pixel(r: &mut impl Read) -> io::Result<Color32> {
    let mut p = [0; 4];
    r.read_exact(&mut p)?;
    Ok(bgrx(&p))
}

impl Decoder {
    pub fn new(w: usize, h: usize) -> Result<Self, String> {
        if w == 0 || h == 0 || w * h > MAX_PIXELS {
            return Err("Schermo troppo grande".into());
        }
        Ok(Self {
            screen: Screen::new(w, h),
            jpeg: JpegQueue::default(),
            tight: std::array::from_fn(|_| Decompress::new(true)),
            zlib: Decompress::new(true),
            zrle: Decompress::new(true),
            packed: Vec::new(),
            data: Vec::new(),
            received: 0,
            continuous: false,
            continuous_supported: false,
            max_side: usize::MAX,
        })
    }
    pub fn with_max_side(mut self, max_side: usize) -> Self {
        self.max_side = max_side;
        self
    }
    fn raw(&mut self, r: &mut impl Read, area: Area) -> io::Result<()> {
        self.data.resize(self.data.len().max(area.w * 4), 0);
        let line = &mut self.data[..area.w * 4];
        for row in self.screen.rows(area) {
            r.read_exact(line)?;
            for (pixel, p) in row.iter_mut().zip(line.as_chunks::<4>().0) {
                *pixel = bgrx(p);
            }
        }
        Ok(())
    }
    pub fn rectangle(
        &mut self,
        r: &mut impl Read,
        x: usize,
        y: usize,
        w: usize,
        h: usize,
        enc: i32,
    ) -> io::Result<()> {
        let area = Area::new(x, y, w, h);
        self.screen.check(area)?;
        if self.jpeg.intersects(&area) {
            self.jpeg.commit(&mut self.screen)?;
        }
        match enc {
            0 => self.raw(r, area)?,
            1 => {
                let sx = u16r(r)? as usize;
                let sy = u16r(r)? as usize;
                let source = Area::new(sx, sy, w, h);
                self.screen.check(source)?;
                if self.jpeg.intersects(&source) {
                    self.jpeg.commit(&mut self.screen)?;
                }
                self.screen.copy(sx, sy, area);
            }
            2 => self.rre(r, area)?,
            5 => self.hextile(r, area)?,
            6 => {
                let n = u32r(r)? as usize;
                let size = w * h * 4;
                let packed = read_into(r, n, &mut self.packed)?;
                let raw = inflate(&mut self.zlib, packed, &mut self.data, size)?;
                if raw.len() != size {
                    return Err(err("zlib incompleto"));
                }
                for (row, line) in self.screen.rows(area).zip(raw.chunks_exact(w * 4)) {
                    for (pixel, p) in row.iter_mut().zip(line.as_chunks::<4>().0) {
                        *pixel = bgrx(p);
                    }
                }
            }
            7 => self.tight(r, area)?,
            16 => self.zrle(r, area)?,
            _ => return Err(err(&format!("Codifica VNC non supportata: {enc}"))),
        }
        Ok(())
    }
    fn rre(&mut self, r: &mut impl Read, area: Area) -> io::Result<()> {
        let count = u32r(r)? as usize;
        if count > MAX_PIXELS {
            return Err(err("Troppi rettangoli RRE"));
        }
        self.screen.fill(area, pixel(r)?);
        for _ in 0..count {
            let color = pixel(r)?;
            let x = u16r(r)? as usize;
            let y = u16r(r)? as usize;
            let w = u16r(r)? as usize;
            let h = u16r(r)? as usize;
            if w == 0 || h == 0 || x + w > area.w || y + h > area.h {
                return Err(err("RRE non valido"));
            }
            self.screen
                .fill(Area::new(area.x + x, area.y + y, w, h), color);
        }
        Ok(())
    }
    fn hextile(&mut self, r: &mut impl Read, area: Area) -> io::Result<()> {
        let (mut bg, mut fg) = (Color32::BLACK, Color32::BLACK);
        for ty in (0..area.h).step_by(16) {
            for tx in (0..area.w).step_by(16) {
                let tile = Area::new(
                    area.x + tx,
                    area.y + ty,
                    (area.w - tx).min(16),
                    (area.h - ty).min(16),
                );
                let flags = u8r(r)?;
                if flags & 1 != 0 {
                    self.raw(r, tile)?;
                    continue;
                }
                if flags & 2 != 0 {
                    bg = pixel(r)?;
                }
                if flags & 4 != 0 {
                    fg = pixel(r)?;
                }
                self.screen.fill(tile, bg);
                if flags & 8 != 0 {
                    for _ in 0..u8r(r)? {
                        let color = if flags & 16 != 0 { pixel(r)? } else { fg };
                        let xy = u8r(r)?;
                        let wh = u8r(r)?;
                        let (x, y) = ((xy >> 4) as usize, (xy & 15) as usize);
                        let (w, h) = ((wh >> 4) as usize + 1, (wh & 15) as usize + 1);
                        if x + w > tile.w || y + h > tile.h {
                            return Err(err("Hextile non valido"));
                        }
                        self.screen
                            .fill(Area::new(tile.x + x, tile.y + y, w, h), color);
                    }
                }
            }
        }
        Ok(())
    }
    fn tight(&mut self, r: &mut impl Read, area: Area) -> io::Result<()> {
        let (w, h) = (area.w, area.h);
        let ctl = u8r(r)?;
        for (i, stream) in self.tight.iter_mut().enumerate() {
            if ctl & (1 << i) != 0 {
                stream.reset(true);
            }
        }
        let mode = ctl >> 4;
        if mode == 8 {
            let mut p = [0; 3];
            r.read_exact(&mut p)?;
            self.screen.fill(area, rgb(&p));
            return Ok(());
        }
        if mode == 9 {
            let n = compact(r)?;
            return self.jpeg.push(area, bytes(r, n)?, &mut self.screen);
        }
        if mode > 7 {
            return Err(err("Compressione Tight non valida"));
        }
        let filter = if mode & 4 != 0 { u8r(r)? } else { 0 };
        if filter > 2 {
            return Err(err("Filtro Tight non supportato"));
        }
        let mut palette = Vec::new();
        if filter == 1 {
            let count = u8r(r)? as usize + 1;
            let mut colors = [0; 256 * 3];
            r.read_exact(&mut colors[..count * 3])?;
            palette.extend(colors[..count * 3].as_chunks::<3>().0.iter().map(rgb));
        }
        let line = match palette.len() {
            0 => w * 3,
            2 => w.div_ceil(8),
            _ => w,
        };
        let expected = line * h;
        let data = if expected < 12 {
            read_into(r, expected, &mut self.packed)?
        } else {
            let n = compact(r)?;
            let packed = read_into(r, n, &mut self.packed)?;
            let stream = &mut self.tight[(mode & 3) as usize];
            inflate(stream, packed, &mut self.data, expected)?
        };
        if data.len() != expected {
            return Err(err("Rettangolo Tight incompleto"));
        }
        let rows = self.screen.rows(area).zip(data.chunks_exact(line));
        if filter == 2 {
            // Each channel is predicted from the pixels to the left, above and between them.
            let mut above = vec![[0; 3]; w];
            for (row, line) in rows {
                let (mut left, mut corner) = ([0; 3], [0; 3]);
                for ((pixel, delta), above) in
                    row.iter_mut().zip(line.as_chunks::<3>().0).zip(&mut above)
                {
                    let mut p = [0; 3];
                    for c in 0..3 {
                        let near = left[c] as i32 + above[c] as i32 - corner[c] as i32;
                        p[c] = delta[c].wrapping_add(near.clamp(0, 255) as u8);
                    }
                    corner = std::mem::replace(above, p);
                    left = p;
                    *pixel = rgb(&p);
                }
            }
        } else if palette.is_empty() {
            for (row, line) in rows {
                for (pixel, p) in row.iter_mut().zip(line.as_chunks::<3>().0) {
                    *pixel = rgb(p);
                }
            }
        } else if let [zero, one] = palette[..] {
            for (row, line) in rows {
                for (pixels, byte) in row.chunks_mut(8).zip(line) {
                    for (i, pixel) in pixels.iter_mut().enumerate() {
                        *pixel = if byte & (128 >> i) != 0 { one } else { zero };
                    }
                }
            }
        } else {
            for (row, line) in rows {
                for (pixel, index) in row.iter_mut().zip(line) {
                    *pixel = *palette
                        .get(*index as usize)
                        .ok_or_else(|| err("Indice palette non valido"))?;
                }
            }
        }
        Ok(())
    }
    fn zrle(&mut self, r: &mut impl Read, area: Area) -> io::Result<()> {
        let n = u32r(r)? as usize;
        let tiles = area.w.div_ceil(64) * area.h.div_ceil(64);
        let packed = read_into(r, n, &mut self.packed)?;
        let max = (area.pixels() * 5 + tiles * 769).min(MAX_PAYLOAD);
        let mut data = Tiles(inflate(&mut self.zrle, packed, &mut self.data, max)?);
        let mut pixels = [Color32::BLACK; 64 * 64];
        let mut palette = [Color32::BLACK; 127];
        for ty in (0..area.h).step_by(64) {
            for tx in (0..area.w).step_by(64) {
                let tile = Area::new(
                    area.x + tx,
                    area.y + ty,
                    (area.w - tx).min(64),
                    (area.h - ty).min(64),
                );
                let pixels = &mut pixels[..tile.pixels()];
                let mode = data.byte()?;
                let palette = &mut palette[..(mode & 127) as usize];
                for (color, p) in palette.iter_mut().zip(data.colors((mode & 127) as usize)?) {
                    *color = bgr(p);
                }
                match mode {
                    0 => {
                        for (pixel, p) in pixels.iter_mut().zip(data.colors(tile.pixels())?) {
                            *pixel = bgr(p);
                        }
                    }
                    1 => {
                        self.screen.fill(tile, palette[0]);
                        continue;
                    }
                    2..=16 => {
                        let bits = match mode {
                            2 => 1,
                            3..=4 => 2,
                            _ => 4,
                        };
                        for row in pixels.chunks_exact_mut(tile.w) {
                            let line = data.take(tile.w.div_ceil(8 / bits))?;
                            for (group, byte) in row.chunks_mut(8 / bits).zip(line) {
                                let mut value = *byte;
                                for pixel in group {
                                    let index = value >> (8 - bits);
                                    value <<= bits;
                                    *pixel = *palette
                                        .get(index as usize)
                                        .ok_or_else(|| err("Palette ZRLE non valida"))?;
                                }
                            }
                        }
                    }
                    128 | 130.. => {
                        let mut index = 0;
                        while index < pixels.len() {
                            let (color, repeated) = if mode == 128 {
                                (bgr(&data.colors(1)?[0]), true)
                            } else {
                                let entry = data.byte()?;
                                let color = *palette
                                    .get((entry & 127) as usize)
                                    .ok_or_else(|| err("Palette ZRLE non valida"))?;
                                (color, entry & 128 != 0)
                            };
                            let end = index + if repeated { data.run()? } else { 1 };
                            pixels
                                .get_mut(index..end)
                                .ok_or_else(|| err("Run ZRLE fuori dai limiti"))?
                                .fill(color);
                            index = end;
                        }
                    }
                    _ => return Err(err("Sottocodifica ZRLE non valida")),
                }
                self.screen.write(tile, pixels);
            }
        }
        Ok(())
    }
    pub(super) fn message(
        &mut self,
        r: &mut impl Read,
        shared: &Arc<Mutex<Shared>>,
        tx: &Sender<Command>,
        ctx: &egui::Context,
        clipboard: bool,
    ) -> io::Result<()> {
        match u8r(r)? {
            0 => self.update(r, shared, tx, ctx)?,
            1 => {
                bytes(r, 3)?;
                let n = u16r(r)? as usize;
                bytes(r, n * 6)?;
            }
            2 => {
                lock(shared).bell += 1;
                ctx.request_repaint();
            }
            3 => {
                bytes(r, 3)?;
                let n = u32r(r)? as usize;
                if n > 1_048_576 {
                    return Err(err("Appunti troppo grandi"));
                }
                let a = bytes(r, n)?;
                if clipboard {
                    lock(shared).clipboard = Some(a.iter().map(|b| char::from(*b)).collect());
                    ctx.request_repaint();
                }
            }
            150 => {
                // The server acknowledged -313. Never send extension messages before this.
                let first = !self.continuous_supported;
                self.continuous_supported = true;
                self.continuous = first;
                lock(shared).continuous = first;
                let (w, h) = (self.screen.w as u16, self.screen.h as u16);
                let message = if first {
                    continuous_updates(w, h)
                } else {
                    request(w, h, true)
                };
                let _ = tx.send(Command::Bytes(message));
            }
            248 => {
                // The server measures the network with this: answering lets it send as much
                // as the connection carries, without filling the queues along the way.
                bytes(r, 3)?;
                let flags = u32r(r)?;
                let n = u8r(r)? as usize;
                let payload = bytes(r, n)?;
                if let Some(answer) = fence(flags, &payload) {
                    let _ = tx.send(Command::Bytes(answer));
                }
            }
            v => return Err(err(&format!("Messaggio server sconosciuto: {v}"))),
        }
        Ok(())
    }
    fn update(
        &mut self,
        r: &mut impl Read,
        shared: &Arc<Mutex<Shared>>,
        tx: &Sender<Command>,
        ctx: &egui::Context,
    ) -> io::Result<()> {
        bytes(r, 1)?;
        let count = u16r(r)?;
        // One request in flight: overlap server work/TCP with this frame's decode.
        if !self.continuous {
            let _ = tx.send(Command::Bytes(request(
                self.screen.w as u16,
                self.screen.h as u16,
                true,
            )));
        }
        let started = Instant::now();
        let mut shown = started;
        let mut dirty = Dirty::default();
        let mut changed = false;
        let mut encoding = "";
        for _ in 0..count {
            let x = u16r(r)? as usize;
            let y = u16r(r)? as usize;
            let w = u16r(r)? as usize;
            let h = u16r(r)? as usize;
            let enc = u32r(r)? as i32;
            match enc {
                -224 => break,
                -223 => {
                    check_screen(w, h, self.max_side)?;
                    self.jpeg.commit(&mut self.screen)?;
                    self.screen = Screen::new(w, h);
                    dirty = Dirty::default();
                    dirty.add(Area::new(0, 0, w, h));
                    if self.continuous {
                        let _ = tx.send(Command::Bytes(continuous_updates(w as u16, h as u16)));
                    }
                    let _ = tx.send(Command::Refresh(w as u16, h as u16));
                }
                -239 => self.cursor(r, shared, Area::new(x, y, w, h))?,
                _ => {
                    self.rectangle(r, x, y, w, h, enc)?;
                    encoding = match enc {
                        7 => "Tight",
                        16 => "ZRLE",
                        5 => "Hextile",
                        6 => "zlib",
                        1 => "CopyRect",
                        2 => "RRE",
                        _ => "Raw",
                    };
                    dirty.add(Area::new(x, y, w, h));
                    self.received += (w * h * 4) as u64;
                }
            }
            changed |= !dirty.is_empty();
            if !dirty.is_empty() && shown.elapsed() >= PARTIAL_UPDATE {
                self.publish(shared, std::mem::take(&mut dirty))?;
                ctx.request_repaint();
                shown = Instant::now();
            }
        }
        if changed {
            self.publish(shared, dirty)?;
            let mut s = lock(shared);
            s.frames += 1;
            s.received = self.received;
            s.decode_ms = started.elapsed().as_secs_f64() * 1000.;
            if !encoding.is_empty() {
                s.encoding = encoding.into();
            }
        }
        ctx.request_repaint();
        Ok(())
    }
    fn cursor(
        &mut self,
        r: &mut impl Read,
        shared: &Arc<Mutex<Shared>>,
        Area { x, y, w, h }: Area,
    ) -> io::Result<()> {
        if w > self.max_side || h > self.max_side || w * h > 1_048_576 {
            return Err(err("Cursore troppo grande"));
        }
        let mut pixels = bytes(r, w * h * 4)?;
        let mask = bytes(r, w.div_ceil(8) * h)?;
        for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (xx, yy) = (i % w, i / w);
            let visible = mask[yy * w.div_ceil(8) + xx / 8] & (128 >> (xx % 8)) != 0;
            p.swap(0, 2);
            p[3] = if visible { 255 } else { 0 };
        }
        lock(shared).cursor = Some(RemoteCursor {
            pixels,
            width: w,
            height: h,
            hot_x: x,
            hot_y: y,
        });
        Ok(())
    }
    /// Hands the changed areas to the interface, replacing the ones it has not taken yet.
    fn publish(&mut self, shared: &Arc<Mutex<Shared>>, mut dirty: Dirty) -> io::Result<()> {
        self.jpeg.commit(&mut self.screen)?;
        let (w, h) = (self.screen.w, self.screen.h);
        {
            let mut s = lock(shared);
            if s.width != w || s.height != h {
                s.patches.clear();
            }
            if !s.patches.is_empty() {
                s.coalesced_updates += 1;
            }
            // Distant patches are still current and stay as they are. Joining one makes the
            // area larger, and it may then reach others: look again from the start.
            let all = s.patches.len() > MAX_PENDING;
            while let Some(i) = s.patches.iter().position(|p| {
                let area = Area::new(p.x, p.y, p.w, p.h);
                all || dirty.reaches(&area)
            }) {
                if let Some(p) = s.patches.remove(i) {
                    dirty.add(Area::new(p.x, p.y, p.w, p.h));
                }
            }
        }
        // Pixel preparation runs on the decoder thread, outside the shared lock.
        let patches: Vec<_> = dirty
            .areas()
            .iter()
            .map(|area| self.screen.patch(*area))
            .collect();
        let mut s = lock(shared);
        s.width = w;
        s.height = h;
        s.patches.extend(patches);
        Ok(())
    }
}

/// Decompressed ZRLE tiles, read in order.
struct Tiles<'a>(&'a [u8]);
impl<'a> Tiles<'a> {
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let (data, rest) = self
            .0
            .split_at_checked(n)
            .ok_or_else(|| err("Rettangolo ZRLE incompleto"))?;
        self.0 = rest;
        Ok(data)
    }
    fn byte(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn colors(&mut self, n: usize) -> io::Result<&'a [[u8; 3]]> {
        Ok(self.take(n * 3)?.as_chunks::<3>().0)
    }
    /// Never longer than the data that describes it, times 255.
    fn run(&mut self) -> io::Result<usize> {
        let mut length = 1;
        loop {
            let n = self.byte()? as usize;
            length += n;
            if n < 255 {
                return Ok(length);
            }
        }
    }
}

#[cfg(test)]
mod tests;
