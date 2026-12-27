//! Speed of the whole reception path: a local server sends prepared screens as fast as the
//! viewer accepts them. No remote computer is involved.
//!
//! `cargo run --release --features dev-tools --example decode_benchmark [width height]`
#[allow(dead_code, unused_imports)]
#[path = "../src/rfb/mod.rs"]
mod rfb;
use flate2::{Compress, Compression, FlushCompress};
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

type Rgb = [u8; 3];

/// A desktop: flat areas, small text and, on the right, a photograph.
struct Screen {
    w: usize,
    h: usize,
    pixels: Vec<Rgb>,
}
impl Screen {
    fn new(w: usize, h: usize, shift: usize) -> Self {
        let mut pixels = vec![[0; 3]; w * h];
        let noise = |x: usize, y: usize| {
            let mut n = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77);
            n ^= n >> 15;
            n = n.wrapping_mul(0x2c1b_3c6d);
            n ^ (n >> 12)
        };
        for y in 0..h {
            for x in 0..w {
                pixels[y * w + x] = if x > w * 3 / 5 {
                    let (fx, fy) = ((x + shift) as f32 / 90., y as f32 / 70.);
                    let base = 120. + 70. * (fx.sin() * fy.cos()) + (noise(x, y) % 14) as f32;
                    [base as u8, (base * 0.8) as u8, (200. - base * 0.6) as u8]
                } else if y % 20 < 12 && (x / 9 + y / 20 * 7) % 11 != 0 {
                    let ink = noise(x + shift, y / 20 * 31 + y % 20) % 5;
                    [[250; 3], [250; 3], [40; 3], [130; 3], [200; 3]][ink as usize]
                } else {
                    [250; 3]
                };
            }
        }
        Self { w, h, pixels }
    }
    fn area(&self, x: usize, y: usize, w: usize, h: usize) -> Vec<Rgb> {
        (y..y + h)
            .flat_map(|row| &self.pixels[row * self.w + x..row * self.w + x + w])
            .copied()
            .collect()
    }
}

fn deflate(stream: &mut Compress, data: &[u8]) -> Vec<u8> {
    let mut out = vec![0; data.len() + data.len() / 8 + 1024];
    let before = stream.total_out();
    stream
        .compress(data, &mut out, FlushCompress::Sync)
        .unwrap();
    out.truncate((stream.total_out() - before) as usize);
    out
}
fn header(message: &mut Vec<u8>, area: [usize; 4], encoding: i32) {
    for n in area {
        message.extend((n as u16).to_be_bytes());
    }
    message.extend(encoding.to_be_bytes());
}
fn compact(message: &mut Vec<u8>, n: usize) {
    message.push((n & 127) as u8 | if n > 127 { 128 } else { 0 });
    if n > 127 {
        message.push((n >> 7 & 127) as u8 | if n > 16383 { 128 } else { 0 });
    }
    if n > 16383 {
        message.push((n >> 14) as u8);
    }
}
fn palette(area: &[Rgb], max: usize) -> Option<(Vec<Rgb>, HashMap<Rgb, usize>)> {
    let (mut colors, mut index) = (Vec::new(), HashMap::new());
    for color in area {
        index.entry(*color).or_insert_with(|| {
            colors.push(*color);
            colors.len() - 1
        });
        if colors.len() > max {
            return None;
        }
    }
    Some((colors, index))
}

struct Encoder {
    zrle: Compress,
    tight: [Compress; 2],
}
impl Encoder {
    fn new() -> Self {
        let stream = || Compress::new(Compression::new(2), true);
        Self {
            zrle: stream(),
            tight: [stream(), stream()],
        }
    }
    fn zrle(&mut self, screen: &Screen) -> Vec<u8> {
        let mut tiles = Vec::new();
        for y in (0..screen.h).step_by(64) {
            for x in (0..screen.w).step_by(64) {
                let (w, h) = (64.min(screen.w - x), 64.min(screen.h - y));
                let area = screen.area(x, y, w, h);
                let colors = palette(&area, 16);
                let bgr = |c: &Rgb| [c[2], c[1], c[0]];
                match colors {
                    Some((colors, _)) if colors.len() == 1 => {
                        tiles.push(1);
                        tiles.extend(bgr(&colors[0]));
                    }
                    Some((colors, index)) => {
                        tiles.push(colors.len() as u8);
                        tiles.extend(colors.iter().flat_map(bgr));
                        let bits = match colors.len() {
                            2 => 1,
                            3..=4 => 2,
                            _ => 4,
                        };
                        for row in area.chunks(w) {
                            for group in row.chunks(8 / bits) {
                                let mut byte = 0;
                                for (i, color) in group.iter().enumerate() {
                                    byte |= (index[color] as u8) << (8 - bits * (i + 1));
                                }
                                tiles.push(byte);
                            }
                        }
                    }
                    None => {
                        tiles.push(0);
                        tiles.extend(area.iter().flat_map(bgr));
                    }
                }
            }
        }
        let packed = deflate(&mut self.zrle, &tiles);
        let mut message = vec![0, 0, 0, 1];
        header(&mut message, [0, 0, screen.w, screen.h], 16);
        message.extend((packed.len() as u32).to_be_bytes());
        message.extend(packed);
        message
    }
    fn tight(&mut self, screen: &Screen, jpeg: Option<u8>) -> Vec<u8> {
        const SIDE: usize = 256;
        let mut message = vec![0, 0];
        let count = screen.w.div_ceil(SIDE) * screen.h.div_ceil(SIDE);
        message.extend((count as u16).to_be_bytes());
        for y in (0..screen.h).step_by(SIDE) {
            for x in (0..screen.w).step_by(SIDE) {
                let (w, h) = (SIDE.min(screen.w - x), SIDE.min(screen.h - y));
                let area = screen.area(x, y, w, h);
                header(&mut message, [x, y, w, h], 7);
                let data = match (palette(&area, 256), jpeg) {
                    (Some((colors, index)), _) if colors.len() > 2 => {
                        message.extend([0x50, 1, (colors.len() - 1) as u8]);
                        message.extend(colors.iter().flatten());
                        let data: Vec<u8> = area.iter().map(|c| index[c] as u8).collect();
                        deflate(&mut self.tight[1], &data)
                    }
                    (_, Some(quality)) => {
                        message.push(0x90);
                        let mut data = Vec::new();
                        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, quality)
                            .encode(
                                area.as_flattened(),
                                w as u32,
                                h as u32,
                                image::ExtendedColorType::Rgb8,
                            )
                            .unwrap();
                        data
                    }
                    _ => {
                        message.push(0);
                        deflate(&mut self.tight[0], area.as_flattened())
                    }
                };
                compact(&mut message, data.len());
                message.extend(data);
            }
        }
        message
    }
}
/// A blinking cursor and a clock: two small areas in opposite corners.
fn corners(w: usize, h: usize, shade: u8) -> Vec<u8> {
    let mut message = vec![0, 0, 0, 2];
    for (x, y) in [(8, 8), (w - 72, h - 24)] {
        header(&mut message, [x, y, 64, 16], 7);
        message.extend([0x80, shade, 90, 160]);
    }
    message
}

fn read(s: &mut TcpStream, n: usize) -> Vec<u8> {
    let mut data = vec![0; n];
    s.read_exact(&mut data).unwrap();
    data
}
fn accept(listener: &TcpListener, w: usize, h: usize) -> TcpStream {
    let (mut s, _) = listener.accept().unwrap();
    s.set_nodelay(true).unwrap();
    s.write_all(b"RFB 003.008\n").unwrap();
    read(&mut s, 12);
    s.write_all(&[1, 1]).unwrap();
    read(&mut s, 1);
    s.write_all(&[0; 4]).unwrap();
    read(&mut s, 1);
    let mut init = Vec::new();
    init.extend((w as u16).to_be_bytes());
    init.extend((h as u16).to_be_bytes());
    init.extend([32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]);
    init.extend([0, 0, 0, 1, b'x']);
    s.write_all(&init).unwrap();
    s
}

fn measure(name: &str, w: usize, h: usize, messages: &[Vec<u8>], frames: usize) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let state = thread::scope(|scope| {
        scope.spawn(|| {
            let mut s = accept(&listener, w, h);
            let mut requests = s.try_clone().unwrap();
            thread::spawn(move || std::io::copy(&mut requests, &mut std::io::sink()));
            for i in 0..frames {
                if s.write_all(&messages[i % messages.len()]).is_err() {
                    break;
                }
            }
            // The viewer closes the connection when it has everything.
            thread::sleep(Duration::from_secs(1));
        });
        let session = rfb::Session::start(
            rfb::Options {
                host: "127.0.0.1".into(),
                port,
                password: String::new(),
                quality: rfb::Quality::Balanced,
                shared: true,
                listen: false,
                listen_port: 5500,
                clipboard: false,
                max_side: 16_384,
            },
            eframe::egui::Context::default(),
        );
        let (mut started, mut uploaded) = (None, 0);
        loop {
            // The interface collects the changes at 60 frames per second.
            thread::sleep(Duration::from_millis(16));
            let mut s = rfb::lock(&session.state);
            if let Some(failure) = &s.failure {
                panic!("{name}: {}", failure.message);
            }
            if s.connected && started.is_none() {
                started = Some(Instant::now());
            }
            uploaded += s.patches.drain(..).map(|p| p.pixels.len()).sum::<usize>();
            if s.frames >= frames as u64 {
                break;
            }
        }
        let seconds = started.unwrap().elapsed().as_secs_f64();
        session.stop();
        (seconds, uploaded)
    });
    let bytes: usize = messages.iter().map(Vec::len).sum::<usize>() / messages.len();
    println!(
        "{name:<18} {:>8.1} updates/s {:>8.2} ms each {:>8.1} KB each {:>9.2} MP to the GPU",
        frames as f64 / state.0,
        state.0 * 1000. / frames as f64,
        bytes as f64 / 1024.,
        state.1 as f64 / 1e6,
    );
}

fn main() {
    let mut numbers = std::env::args().skip(1).filter_map(|a| a.parse().ok());
    let w: usize = numbers.next().unwrap_or(2560);
    let h: usize = numbers.next().unwrap_or(1440);
    println!("{w} × {h}");
    let frames = 30;
    // Compressed streams continue from one message to the next, so none may be repeated.
    let screens: Vec<Screen> = (0..6).map(|i| Screen::new(w, h, i * 5)).collect();
    let screens = || screens.iter().cycle().take(frames);
    let mut encoder = Encoder::new();
    let zrle: Vec<_> = screens().map(|s| encoder.zrle(s)).collect();
    measure("ZRLE", w, h, &zrle, frames);
    let mut encoder = Encoder::new();
    let tight: Vec<_> = screens().map(|s| encoder.tight(s, None)).collect();
    measure("Tight lossless", w, h, &tight, frames);
    let mut encoder = Encoder::new();
    let jpeg: Vec<_> = screens().map(|s| encoder.tight(s, Some(92))).collect();
    measure("Tight + JPEG", w, h, &jpeg, frames);
    let small: Vec<Vec<u8>> = (0..2).map(|i| corners(w, h, i * 90)).collect();
    measure("Two small areas", w, h, &small, 2000);
}
