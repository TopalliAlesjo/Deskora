use crate::rfb::{
    self, FailureKind, Quality, Session,
    decoder::Decoder,
    handshake::{handshake, vnc_response},
    messages::request,
};
use des::cipher::{BlockDecrypt, KeyInit, generic_array::GenericArray};
use eframe::egui;
use flate2::{Compress, Compression, FlushCompress};
use std::time::{Duration, Instant};
use std::{
    io::{Cursor, Read, Write},
    net::TcpListener,
    sync::mpsc,
    thread,
};

fn pack(c: &mut Compress, data: &[u8]) -> Vec<u8> {
    let mut out = vec![0; data.len() * 2 + 1024];
    let before = c.total_out();
    c.compress(data, &mut out, FlushCompress::Sync).unwrap();
    out.truncate((c.total_out() - before) as usize);
    out
}
fn compact(n: usize) -> Vec<u8> {
    if n < 128 {
        vec![n as u8]
    } else if n < 16384 {
        vec![(n as u8 & 127) | 128, (n >> 7) as u8]
    } else {
        vec![
            (n as u8 & 127) | 128,
            ((n >> 7) as u8 & 127) | 128,
            (n >> 14) as u8,
        ]
    }
}
fn rgb(d: &Decoder, x: usize, y: usize) -> [u8; 4] {
    d.screen.pixels[y * d.screen.w + x].to_array()
}
#[test]
fn address_rules() {
    assert_eq!(
        rfb::parse_address(" 192.168.1.10 ", 5900).unwrap(),
        ("192.168.1.10".into(), 5900)
    );
    assert_eq!(
        rfb::parse_address("pc::5902", 5900).unwrap(),
        ("pc".into(), 5902)
    );
    assert_eq!(rfb::parse_address("pc:2", 5900).unwrap().1, 5902);
    assert_eq!(rfb::parse_address("pc:0", 5900).unwrap().1, 5900);
    assert_eq!(rfb::parse_address("pc:2", 6000).unwrap().1, 6002);
    assert_eq!(rfb::parse_address("pc:0", 6000).unwrap().1, 6000);
    assert_eq!(rfb::parse_address("pc:99", 6000).unwrap().1, 6099);
    assert_eq!(rfb::parse_address("pc:100", 6000).unwrap().1, 100);
    assert_eq!(rfb::parse_address("pc::2", 6000).unwrap().1, 2);
    assert_eq!(rfb::parse_address("pc:35", 65500).unwrap().1, 65535);
    assert!(rfb::parse_address("pc:36", 65500).is_err());
    assert!(rfb::parse_address("pc:0", 0).is_err());
    assert_eq!(
        rfb::parse_address("[::1]:5999", 5900).unwrap(),
        ("::1".into(), 5999)
    );
    assert_eq!(rfb::parse_address("::1", 5902).unwrap().1, 5902);
    for s in ["", "http://pc", "pc::0", "pc:99999", "bad host", "[::1"] {
        assert!(rfb::parse_address(s, 5900).is_err(), "{s}");
    }
}
#[test]
fn raw_and_overlapping_copyrect() {
    let mut d = Decoder::new(4, 1).unwrap();
    d.rectangle(
        &mut Cursor::new([1, 2, 3, 0, 4, 5, 6, 0, 7, 8, 9, 0, 10, 11, 12, 0]),
        0,
        0,
        4,
        1,
        0,
    )
    .unwrap();
    assert_eq!(rgb(&d, 0, 0), [3, 2, 1, 255]);
    d.rectangle(&mut Cursor::new([0, 0, 0, 0]), 1, 0, 3, 1, 1)
        .unwrap();
    assert_eq!(rgb(&d, 3, 0), [9, 8, 7, 255]);
    assert_eq!(rgb(&d, 2, 0), [6, 5, 4, 255]);
}
#[test]
fn tight_fill_palette_and_gradient() {
    let mut d = Decoder::new(9, 2).unwrap();
    d.rectangle(&mut Cursor::new([0x80, 10, 20, 30]), 0, 0, 9, 2, 7)
        .unwrap();
    assert_eq!(rgb(&d, 8, 1), [10, 20, 30, 255]);
    let palette = [
        0x40, 1, 1, 255, 0, 0, 0, 255, 0, 0b10101010, 0b10000000, 0b01010101, 0,
    ];
    d.rectangle(&mut Cursor::new(palette), 0, 0, 9, 2, 7)
        .unwrap();
    assert_eq!(rgb(&d, 8, 0), [0, 255, 0, 255]);
    assert_eq!(rgb(&d, 8, 1), [255, 0, 0, 255]);
    d.rectangle(
        &mut Cursor::new([0x40, 2, 100, 50, 25, 10, 10, 10]),
        0,
        0,
        2,
        1,
        7,
    )
    .unwrap();
    assert_eq!(rgb(&d, 1, 0), [110, 60, 35, 255]);
}
#[test]
fn tight_preserves_zlib_stream_between_rectangles() {
    let mut d = Decoder::new(4, 2).unwrap();
    let mut c = Compress::new(Compression::fast(), true);
    for row in 0..2 {
        let data = [10 + row as u8, 20, 30].repeat(4);
        let compressed = pack(&mut c, &data);
        let mut input = vec![if row == 0 { 1 } else { 0 }];
        input.extend(compact(compressed.len()));
        input.extend(compressed);
        d.rectangle(&mut Cursor::new(input), 0, row, 4, 1, 7)
            .unwrap();
        assert_eq!(rgb(&d, 3, row), [10 + row as u8, 20, 30, 255]);
    }
}
#[test]
fn zrle_raw_packed_palette_and_runs() {
    for (data, expected) in [
        (
            vec![0, 30, 20, 10, 60, 50, 40, 90, 80, 70, 120, 110, 100],
            [100, 110, 120, 255],
        ),
        (vec![2, 0, 0, 255, 0, 255, 0, 0b01010000], [0, 255, 0, 255]),
        (vec![128, 10, 20, 30, 3], [30, 20, 10, 255]),
        (vec![130, 0, 0, 255, 0, 255, 0, 129, 3], [0, 255, 0, 255]),
    ] {
        let packed = pack(&mut Compress::new(Compression::fast(), true), &data);
        let mut input = (packed.len() as u32).to_be_bytes().to_vec();
        input.extend(packed);
        let mut d = Decoder::new(4, 2).unwrap();
        d.rectangle(&mut Cursor::new(input), 0, 0, 4, 1, 16)
            .unwrap();
        assert_eq!(rgb(&d, 3, 0), expected);
    }
}
#[test]
fn rejects_invalid_rectangles_and_palette_indices() {
    let mut d = Decoder::new(4, 4).unwrap();
    assert!(d.rectangle(&mut Cursor::new([]), 3, 3, 4, 4, 0).is_err());
    assert!(
        d.rectangle(&mut Cursor::new([0x40, 1, 0, 1, 2, 3, 7]), 0, 0, 1, 1, 7)
            .is_err()
    );
    assert!(
        d.rectangle(&mut Cursor::new([0xf0]), 0, 0, 1, 1, 7)
            .is_err()
    );
    assert!(Decoder::new(65535, 65535).is_err());
}
#[test]
fn vnc_des_challenge_uses_reversed_key_and_eight_byte_limit() {
    let challenge = std::array::from_fn(|i| i as u8);
    let response = vnc_response("password ignored", challenge);
    assert_eq!(response, vnc_response("password", challenge));
    let cipher = des::Des::new(GenericArray::from_slice(&[
        0x0e, 0x86, 0xce, 0xce, 0xee, 0xf6, 0x4e, 0x26,
    ]));
    let mut decrypted = response;
    for block in decrypted.as_chunks_mut::<8>().0 {
        cipher.decrypt_block(GenericArray::from_mut_slice(block));
    }
    assert_eq!(decrypted, challenge);
}

fn read_n(s: &mut impl Read, n: usize) -> Vec<u8> {
    let mut v = vec![0; n];
    s.read_exact(&mut v).unwrap();
    v
}
fn server_init(s: &mut impl Write) {
    s.write_all(&8u16.to_be_bytes()).unwrap();
    s.write_all(&4u16.to_be_bytes()).unwrap();
    s.write_all(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0])
        .unwrap();
    s.write_all(&7u32.to_be_bytes()).unwrap();
    s.write_all(b"Test PC").unwrap();
}
fn rect_header(x: u16, y: u16, w: u16, h: u16, e: i32) -> Vec<u8> {
    let mut v = Vec::new();
    for n in [x, y, w, h] {
        v.extend(n.to_be_bytes());
    }
    v.extend(e.to_be_bytes());
    v
}

#[test]
fn live_rfb_auth_frame_clipboard_input_and_cancellation() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let (done_tx, done_rx) = mpsc::channel();
    let server = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
        s.write_all(b"RFB 003.008\n").unwrap();
        assert_eq!(read_n(&mut s, 12), b"RFB 003.008\n");
        s.write_all(&[1, 2]).unwrap();
        assert_eq!(read_n(&mut s, 1), [2]);
        let challenge: [u8; 16] = std::array::from_fn(|i| i as u8);
        s.write_all(&challenge).unwrap();
        let mut response = read_n(&mut s, 16);
        let cipher = des::Des::new(GenericArray::from_slice(&[
            0x0e, 0x86, 0xce, 0xce, 0xee, 0xf6, 0x4e, 0x26,
        ]));
        for block in response.as_chunks_mut::<8>().0 {
            cipher.decrypt_block(GenericArray::from_mut_slice(block));
        }
        assert_eq!(response, challenge);
        s.write_all(&0u32.to_be_bytes()).unwrap();
        assert_eq!(read_n(&mut s, 1), [1]);
        server_init(&mut s);
        assert_eq!(
            read_n(&mut s, 20),
            [
                0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0
            ]
        );
        let enc = read_n(&mut s, 4);
        let n = u16::from_be_bytes([enc[2], enc[3]]) as usize;
        let encodings = read_n(&mut s, n * 4);
        assert!(
            encodings
                .as_chunks::<4>()
                .0
                .iter()
                .any(|e| *e == 7i32.to_be_bytes())
        );
        assert!(
            !encodings
                .as_chunks::<4>()
                .0
                .iter()
                .any(|e| *e == (-26i32).to_be_bytes())
        );
        assert_eq!(read_n(&mut s, 10), request(8, 4, false));
        let mut update = vec![0, 0, 0, 2];
        update.extend(rect_header(0, 0, 2, 2, 7));
        update.extend([0x80, 210, 140, 60]);
        update.extend(rect_header(2, 0, 2, 2, 1));
        update.extend([0, 0, 0, 0]);
        s.write_all(&update).unwrap();
        s.write_all(&[3, 0, 0, 0, 0, 0, 0, 4, b'C', b'a', b'f', 0xe9])
            .unwrap();
        let (mut pointer, mut key, mut clipboard) = (false, false, false);
        while !(pointer && key && clipboard) {
            match read_n(&mut s, 1)[0] {
                3 => {
                    read_n(&mut s, 9);
                }
                4 => {
                    let a = read_n(&mut s, 7);
                    key |= a == [1, 0, 0, 0, 0, 0, b'a'];
                }
                5 => {
                    let a = read_n(&mut s, 5);
                    pointer |= a == [1, 0, 2, 0, 1];
                }
                6 => {
                    read_n(&mut s, 3);
                    let n = u32::from_be_bytes(read_n(&mut s, 4).try_into().unwrap()) as usize;
                    clipboard = read_n(&mut s, n) == b"local text";
                }
                other => panic!("unexpected {other}"),
            }
        }
        done_tx.send(()).unwrap();
        let mut a = [0];
        let _ = s.read(&mut a);
    });
    let session = Session::start(
        rfb::Options {
            host: "127.0.0.1".into(),
            port,
            password: "password".into(),
            quality: Quality::Sharp,
            shared: true,
            listen: false,
            listen_port: 5500,
            clipboard: true,
            max_side: 16_384,
        },
        egui::Context::default(),
    );
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let s = session.state.lock().unwrap();
        assert!(s.failure.is_none(), "{:?}", s.failure);
        if s.frames == 1 && s.clipboard.is_some() {
            assert_eq!(s.name, "Test PC");
            assert_eq!(s.clipboard.as_deref(), Some("Café"));
            let p = &s.patches[0];
            assert_eq!(p.w, 4);
            assert_eq!(p.pixels, vec![egui::Color32::from_rgb(210, 140, 60); 8]);
            break;
        }
        drop(s);
        assert!(Instant::now() < deadline, "frame timeout");
        thread::sleep(Duration::from_millis(5));
    }
    session.send(rfb::pointer(2, 1, 1));
    session.send(rfb::key(b'a' as u32, true));
    session.send(rfb::cut_text("local text"));
    done_rx.recv_timeout(Duration::from_secs(4)).unwrap();
    session.stop();
    server.join().unwrap();
}
#[test]
fn failed_authentication_is_reported_without_a_frame() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        s.write_all(b"RFB 003.008\n").unwrap();
        read_n(&mut s, 12);
        s.write_all(&[1, 2]).unwrap();
        read_n(&mut s, 1);
        s.write_all(&[0; 16]).unwrap();
        read_n(&mut s, 16);
        s.write_all(&[0, 0, 0, 1, 0, 0, 0, 3, b'b', b'a', b'd'])
            .unwrap();
    });
    let session = Session::start(
        rfb::Options {
            host: "127.0.0.1".into(),
            port,
            password: "wrong".into(),
            quality: Quality::Sharp,
            shared: true,
            listen: false,
            listen_port: 5500,
            clipboard: false,
            max_side: 16_384,
        },
        egui::Context::default(),
    );
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let s = session.state.lock().unwrap();
        if let Some(failure) = &s.failure {
            assert_eq!(failure.kind, FailureKind::Rejected);
            assert!(failure.message.ends_with("bad"));
            assert_eq!(s.frames, 0);
            break;
        }
        drop(s);
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
    session.stop();
    server.join().unwrap();
}
#[test]
fn listen_can_be_cancelled_and_releases_its_port() {
    let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l);
    let session = Session::start(
        rfb::Options {
            host: String::new(),
            port: 5900,
            password: String::new(),
            quality: Quality::Sharp,
            shared: true,
            listen: true,
            listen_port: port,
            clipboard: false,
            max_side: 16_384,
        },
        egui::Context::default(),
    );
    thread::sleep(Duration::from_millis(80));
    session.stop();
    thread::sleep(Duration::from_millis(100));
    assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());
}

#[test]
fn compatible_versions_and_tight_security_negotiate() {
    let o = rfb::Options {
        host: "pc".into(),
        port: 5900,
        password: String::new(),
        quality: Quality::Balanced,
        shared: true,
        listen: false,
        listen_port: 5500,
        clipboard: true,
        max_side: 16_384,
    };
    for (major, minor, version, tight) in [
        (3, 3, 3, false),
        (3, 4, 3, false),
        (3, 6, 3, false),
        (3, 7, 7, false),
        (3, 8, 8, false),
        (3, 8, 8, true),
        (3, 889, 8, false),
        (4, 0, 8, false),
        (999, 999, 8, false),
    ] {
        let mut wire = format!("RFB {major:03}.{minor:03}\n").into_bytes();
        if version == 3 {
            wire.extend(1u32.to_be_bytes());
        } else {
            wire.extend([1, if tight { 16 } else { 1 }]);
        }
        if tight {
            wire.extend(0u32.to_be_bytes());
            wire.extend(1u32.to_be_bytes());
            wire.extend(1u32.to_be_bytes());
            wire.extend(*b"STDVNOAUTH__");
        }
        if version == 8 {
            wire.extend(0u32.to_be_bytes());
        }
        server_init(&mut wire);
        if tight {
            wire.extend([0; 8]);
        }
        let mut reader = Cursor::new(wire);
        let mut sent = vec![];
        let (w, h, name) = handshake(&mut reader, &mut sent, &o).unwrap();
        assert_eq!((w, h, name), (8, 4, "Test PC".into()));
        assert_eq!(&sent[..12], format!("RFB 003.{version:03}\n").as_bytes());
        assert_eq!(reader.position() as usize, reader.get_ref().len());
    }
    for banner in [
        b"RFB 003,008\n",
        b"RFB +03.008\n",
        b"RFB 003.+08\n",
        b"RFB 003.008!",
        b"BAD 003.008\n",
        b"RFB 002.999\n",
        b"RFB 003.002\n",
    ] {
        let mut sent = vec![];
        assert!(handshake(&mut Cursor::new(banner), &mut sent, &o).is_err());
        assert!(
            sent.is_empty(),
            "Invalid banner must be rejected before replying"
        );
    }
}

#[test]
fn quality_rules_reach_the_wire() {
    for level in 0..=9 {
        assert_eq!(rfb::jpeg_encoding(level), Some(-32 + level));
        assert_eq!(rfb::compression_encoding(level), Some(-256 + level));
    }
    for level in [-2, -1, 10, 256] {
        assert_eq!(rfb::jpeg_encoding(level), None);
        assert_eq!(rfb::compression_encoding(level), None);
    }
    for (quality, expected) in [
        (Quality::Sharp, vec![-254]),
        (Quality::Balanced, vec![-24, -254]),
        (Quality::Fluid, vec![-26, -255]),
    ] {
        let o = rfb::Options {
            host: "pc".into(),
            port: 5900,
            password: String::new(),
            quality,
            shared: true,
            listen: false,
            listen_port: 5500,
            clipboard: true,
            max_side: 16_384,
        };
        let mut wire = b"RFB 003.008\n".to_vec();
        wire.extend([1, 1, 0, 0, 0, 0]);
        server_init(&mut wire);
        let mut sent = vec![];
        handshake(&mut Cursor::new(wire), &mut sent, &o).unwrap();
        // Banner 12, security selection 1, shared flag 1, pixel format 20.
        assert_eq!(&sent[34..36], &[2, 0]);
        let count = u16::from_be_bytes([sent[36], sent[37]]) as usize;
        assert_eq!(sent.len(), 38 + count * 4);
        let levels: Vec<i32> = sent[38..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| i32::from_be_bytes(*b))
            .filter(|n| (-32..=-23).contains(n) || (-256..=-247).contains(n))
            .collect();
        assert_eq!(levels, expected);
    }
}
#[test]
fn hextile_rre_and_zlib_have_exact_colors() {
    let mut d = Decoder::new(4, 4).unwrap();
    d.rectangle(
        &mut Cursor::new([14, 1, 2, 3, 0, 4, 5, 6, 0, 1, 0x11, 0x11]),
        0,
        0,
        4,
        4,
        5,
    )
    .unwrap();
    assert_eq!(rgb(&d, 0, 0), [3, 2, 1, 255]);
    assert_eq!(rgb(&d, 2, 2), [6, 5, 4, 255]);
    let mut rre = 1u32.to_be_bytes().to_vec();
    rre.extend([10, 20, 30, 0, 100, 110, 120, 0]);
    for n in [1u16, 1, 2, 2] {
        rre.extend(n.to_be_bytes());
    }
    d.rectangle(&mut Cursor::new(rre), 0, 0, 4, 4, 2).unwrap();
    assert_eq!(rgb(&d, 2, 2), [120, 110, 100, 255]);
    let raw = [40, 50, 60, 0].repeat(16);
    let packed = pack(&mut Compress::new(Compression::fast(), true), &raw);
    let mut stream = (packed.len() as u32).to_be_bytes().to_vec();
    stream.extend(packed);
    d.rectangle(&mut Cursor::new(stream), 0, 0, 4, 4, 6)
        .unwrap();
    assert_eq!(rgb(&d, 3, 3), [60, 50, 40, 255]);
}
#[test]
fn listening_receives_a_session_from_the_remote_computer() {
    let probe = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let session = Session::start(
        rfb::Options {
            host: String::new(),
            port: 5900,
            password: String::new(),
            quality: Quality::Balanced,
            shared: true,
            listen: true,
            listen_port: port,
            clipboard: false,
            max_side: 16_384,
        },
        egui::Context::default(),
    );
    let start = Instant::now();
    let mut s = loop {
        match std::net::TcpStream::connect(("127.0.0.1", port)) {
            Ok(s) => break s,
            Err(e) => assert!(start.elapsed() < Duration::from_secs(4), "{e}"),
        }
        thread::sleep(Duration::from_millis(20));
    };
    s.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
    // The remote computer may take a moment: the viewer must wait for it.
    thread::sleep(Duration::from_millis(200));
    s.write_all(b"RFB 003.008\n").unwrap();
    assert_eq!(read_n(&mut s, 12), b"RFB 003.008\n");
    s.write_all(&[1, 1]).unwrap();
    assert_eq!(read_n(&mut s, 1), [1]);
    s.write_all(&0u32.to_be_bytes()).unwrap();
    assert_eq!(read_n(&mut s, 1), [1]);
    server_init(&mut s);
    while !session.state.lock().unwrap().connected {
        assert!(start.elapsed() < Duration::from_secs(8));
        thread::sleep(Duration::from_millis(10));
    }
    session.stop();
}

fn options(listen: bool, max_side: usize) -> rfb::Options {
    rfb::Options {
        host: "pc".into(),
        port: 5900,
        password: "secret".into(),
        quality: Quality::Sharp,
        shared: true,
        listen,
        listen_port: 5500,
        clipboard: false,
        max_side,
    }
}
#[test]
fn images_beyond_the_graphics_card_limit_are_refused() {
    let mut wire = b"RFB 003.008\n".to_vec();
    wire.extend([1, 1, 0, 0, 0, 0]);
    server_init(&mut wire); // 8 × 4
    let start = |side| {
        handshake(
            &mut Cursor::new(&wire),
            &mut Vec::new(),
            &options(false, side),
        )
    };
    assert!(start(8).is_ok());
    assert!(start(7).is_err());

    let shared = std::sync::Arc::new(std::sync::Mutex::new(rfb::Shared::default()));
    let (tx, _rx) = mpsc::channel();
    for (w, h, encoding, valid) in [
        (16, 1, -223, true),
        (17, 1, -223, false),
        (1, 17, -223, false),
        (0, 1, -223, false),
        (16, 1, -239, true),
        (17, 1, -239, false),
    ] {
        let mut message = vec![0, 0, 0, 1];
        message.extend(rect_header(0, 0, w, h, encoding));
        message.extend([0; 256]);
        let result = Decoder::new(8, 4).unwrap().with_max_side(16).message(
            &mut Cursor::new(message),
            &shared,
            &tx,
            &egui::Context::default(),
            false,
        );
        assert_eq!(result.is_ok(), valid, "{w} × {h}, {encoding}");
    }
}
#[test]
fn a_computer_that_calls_us_never_receives_a_password() {
    for wire in [
        b"RFB 003.008\n\x01\x02".to_vec(),
        b"RFB 003.003\n\0\0\0\x02".to_vec(),
        // Tight security offering only the VNC password.
        [
            b"RFB 003.008\n\x01\x10\0\0\0\0\0\0\0\x01\0\0\0\x02".to_vec(),
            vec![0; 12],
        ]
        .concat(),
    ] {
        let wire = [wire, vec![7; 16], vec![0; 4]].concat();
        let mut sent = vec![];
        let error = handshake(&mut Cursor::new(wire), &mut sent, &options(true, 100)).unwrap_err();
        assert!(error.to_string().contains("non la invia"), "{error}");
        assert!(sent.len() < 12 + 16, "An answer to the challenge was sent");
    }
}
#[test]
fn a_silent_refusal_is_still_a_wrong_password() {
    let start = [b"RFB 003.008\n\x01\x02".to_vec(), vec![0; 16]].concat();
    for end in [vec![], vec![0, 0, 0, 1], vec![0, 0, 0, 1, 0, 0, 0, 0]] {
        let wire = [start.clone(), end].concat();
        let error = handshake(
            &mut Cursor::new(wire),
            &mut Vec::new(),
            &options(false, 100),
        )
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
        assert!(error.to_string().contains("Password non corretta"));
    }
}
#[test]
fn clipboard_lines_are_separated_as_the_protocol_requires() {
    assert_eq!(rfb::cut_text("a\r\nb\nc")[8..], *b"a\nb\nc");
}
#[cfg(windows)]
#[test]
fn quiet_connections_are_probed() {
    use std::os::windows::io::AsRawSocket;
    use windows_sys::Win32::Networking::WinSock::*;
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let stream = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    super::session::keep_alive(&stream).unwrap();
    for (level, option, expected) in [
        (SOL_SOCKET, SO_KEEPALIVE, 1),
        (IPPROTO_TCP, TCP_KEEPIDLE, 10),
        (IPPROTO_TCP, TCP_KEEPINTVL, 5),
        (IPPROTO_TCP, TCP_KEEPCNT, 4),
    ] {
        let (mut value, mut size) = (0_u32, 4_i32);
        // SAFETY: the socket is open and `value` has room for the four bytes requested.
        let result = unsafe {
            getsockopt(
                stream.as_raw_socket() as usize,
                level,
                option,
                (&raw mut value).cast(),
                &mut size,
            )
        };
        assert_eq!((result, value), (0, expected));
    }
}
#[test]
fn a_refusal_before_the_password_always_has_an_explanation() {
    for end in [vec![0], vec![0, 0, 0, 0, 0], vec![0, 0, 0, 0, 1, b'\n']] {
        let wire = [b"RFB 003.008\n".to_vec(), end].concat();
        let error = handshake(
            &mut Cursor::new(wire),
            &mut Vec::new(),
            &options(false, 100),
        )
        .unwrap_err();
        assert_ne!(error.kind(), std::io::ErrorKind::PermissionDenied);
        assert!(error.to_string().contains("rifiutato"), "{error}");
    }
}
#[test]
fn a_panic_in_a_session_leaves_its_state_readable() {
    let state = std::sync::Arc::new(std::sync::Mutex::new(rfb::Shared::default()));
    let other = state.clone();
    let result = thread::spawn(move || {
        let _guard = other.lock().unwrap();
        panic!("expected by the test");
    })
    .join();
    assert!(result.is_err() && state.is_poisoned());
    assert!(!rfb::lock(&state).connected);
}

/// Pixels that do not repeat, so that a misplaced one is always noticed.
fn noise(w: usize, h: usize) -> Vec<[u8; 3]> {
    let mut n = 1_u32;
    (0..w * h)
        .map(|_| {
            n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            [(n >> 24) as u8, (n >> 16) as u8, (n >> 8) as u8]
        })
        .collect()
}
fn assert_screen(d: &Decoder, (x, y): (usize, usize), w: usize, expected: &[[u8; 3]]) {
    for (i, p) in expected.iter().enumerate() {
        let (px, py) = (x + i % w, y + i / w);
        assert_eq!(rgb(d, px, py), [p[0], p[1], p[2], 255], "{px}, {py}");
    }
}
#[test]
fn large_areas_are_exact_across_buffers_tiles_and_updates() {
    let (w, h) = (150, 170); // More than one ZRLE tile and one decompression buffer.
    let mut d = Decoder::new(200, 200).unwrap();
    let mut streams: [Compress; 3] =
        std::array::from_fn(|_| Compress::new(Compression::fast(), true));
    let mut picture = noise(w, h);
    for _ in 0..3 {
        picture.rotate_left(1);
        // Tight, full color.
        let packed = pack(&mut streams[0], picture.as_flattened());
        let input = [vec![0], compact(packed.len()), packed].concat();
        d.rectangle(&mut Cursor::new(input), 7, 5, w, h, 7).unwrap();
        assert_screen(&d, (7, 5), w, &picture);

        // Tight, gradient filter on another stream.
        let mut deltas = Vec::new();
        for (i, p) in picture.iter().enumerate() {
            let at = |dx: usize, dy: usize, c: usize| {
                if i % w < dx || i / w < dy {
                    0
                } else {
                    i32::from(picture[i - dx - dy * w][c])
                }
            };
            for (c, value) in p.iter().enumerate() {
                let near = (at(1, 0, c) + at(0, 1, c) - at(1, 1, c)).clamp(0, 255);
                deltas.push(value.wrapping_sub(near as u8));
            }
        }
        let packed = pack(&mut streams[1], &deltas);
        let input = [vec![0x50, 2], compact(packed.len()), packed].concat();
        d.rectangle(&mut Cursor::new(input), 40, 30, w, h, 7)
            .unwrap();
        assert_screen(&d, (40, 30), w, &picture);

        // ZRLE, raw tiles.
        let mut tiles = Vec::new();
        for ty in (0..h).step_by(64) {
            for tx in (0..w).step_by(64) {
                tiles.push(0);
                for y in ty..h.min(ty + 64) {
                    for x in tx..w.min(tx + 64) {
                        let p = picture[y * w + x];
                        tiles.extend([p[2], p[1], p[0]]);
                    }
                }
            }
        }
        let packed = pack(&mut streams[2], &tiles);
        let input = [(packed.len() as u32).to_be_bytes().to_vec(), packed].concat();
        d.rectangle(&mut Cursor::new(input), 0, 0, w, h, 16)
            .unwrap();
        assert_screen(&d, (0, 0), w, &picture);
    }
}
#[test]
fn compressed_data_must_match_the_area() {
    let send = |encoding, content: &[u8], truncated: usize| {
        let packed = pack(&mut Compress::new(Compression::fast(), true), content);
        let packed = &packed[..packed.len() - truncated];
        let size = match encoding {
            7 => [vec![0], compact(packed.len())].concat(),
            _ => (packed.len() as u32).to_be_bytes().to_vec(),
        };
        let input = [size, packed.to_vec()].concat();
        Decoder::new(80, 80)
            .unwrap()
            .rectangle(&mut Cursor::new(input), 0, 0, 80, 80, encoding)
    };
    let picture = noise(80, 80);
    let data = picture.as_flattened();
    assert!(send(7, data, 0).is_ok());
    assert!(send(7, &data[1..], 0).is_err());
    assert!(send(7, &[data, &[0]].concat(), 0).is_err());
    assert!(send(7, data, 100).is_err());
    // ZRLE: a missing tile, a run longer than its tile, a color outside the palette.
    assert!(send(16, &[1, 0, 0, 0].repeat(4), 0).is_ok());
    assert!(send(16, &[1, 0, 0, 0].repeat(3), 0).is_err());
    let run = |extra| [vec![128, 1, 2, 3], vec![255; 16], vec![extra]].concat();
    let rest = [1, 0, 0, 0].repeat(3);
    assert!(send(16, &[run(15), rest.clone()].concat(), 0).is_ok());
    assert!(send(16, &[run(16), rest.clone()].concat(), 0).is_err());
    assert!(send(16, &[vec![130, 0, 0, 0, 0, 0, 0, 2], rest].concat(), 0).is_err());
}

fn jpeg(w: usize, h: usize, color: [u8; 3]) -> Vec<u8> {
    let mut data = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 95)
        .encode(
            &color.repeat(w * h),
            w as u32,
            h as u32,
            image::ExtendedColorType::Rgb8,
        )
        .unwrap();
    [vec![0x90], compact(data.len()), data].concat()
}
/// Handles one update and returns what was sent back to the server.
fn receive(
    d: &mut Decoder,
    shared: &std::sync::Arc<std::sync::Mutex<rfb::Shared>>,
    message: impl Read,
) -> std::io::Result<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    let mut message = message;
    d.message(&mut message, shared, &tx, &egui::Context::default(), false)?;
    drop(tx);
    Ok(rx
        .iter()
        .flat_map(|command| match command {
            rfb::Command::Bytes(bytes) => bytes,
            _ => vec![],
        })
        .collect())
}
fn update(rectangles: &[([u16; 4], i32, Vec<u8>)]) -> Vec<u8> {
    let mut message = vec![0, 0];
    message.extend((rectangles.len() as u16).to_be_bytes());
    for ([x, y, w, h], encoding, data) in rectangles {
        message.extend(rect_header(*x, *y, *w, *h, *encoding));
        message.extend(data);
    }
    message
}
#[test]
fn jpeg_areas_respect_the_order_of_the_server() {
    let mut d = Decoder::new(64, 64).unwrap();
    let shared = Default::default();
    let near = |a: [u8; 4], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3);
    let (red, blue) = ([200, 30, 20], [10, 40, 190]);
    let message = update(&[
        ([0, 0, 32, 32], 7, jpeg(32, 32, red)),
        // Covers part of an image still being decoded, then is covered by another one.
        ([8, 8, 8, 8], 7, vec![0x80, 1, 2, 3]),
        ([0, 32, 32, 32], 7, jpeg(32, 32, blue)),
        // Copies from an image still being decoded.
        ([32, 0, 16, 16], 1, vec![0, 0, 0, 32]),
        ([10, 10, 2, 2], 7, jpeg(2, 2, blue)),
    ]);
    receive(&mut d, &shared, Cursor::new(message)).unwrap();
    assert!(near(rgb(&d, 0, 0), red));
    assert_eq!(rgb(&d, 8, 8), [1, 2, 3, 255]);
    assert!(near(rgb(&d, 11, 11), blue));
    assert!(near(rgb(&d, 0, 63), blue));
    assert!(near(rgb(&d, 47, 15), blue));
    assert_eq!(rgb(&d, 48, 0), [0, 0, 0, 255]);

    let mut broken = jpeg(32, 32, red);
    broken[10..].fill(0);
    for data in [broken, jpeg(32, 31, red), jpeg(16, 64, red)] {
        let message = update(&[([0, 0, 32, 32], 7, data)]);
        assert!(receive(&mut d, &shared, Cursor::new(message)).is_err());
    }
}
#[test]
fn only_what_changed_reaches_the_interface() {
    let mut d = Decoder::new(2000, 1000).unwrap();
    let shared = std::sync::Arc::new(std::sync::Mutex::new(rfb::Shared::default()));
    let dot = |x, y, shade| update(&[([x, y, 10, 10], 7, vec![0x80, shade, 0, 0])]);
    let corners = [dot(0, 0, 1), dot(1990, 990, 2), dot(1990, 990, 3)];
    for message in corners {
        receive(&mut d, &shared, Cursor::new(message)).unwrap();
    }
    let mut state = shared.lock().unwrap();
    // Three updates while the interface was busy: only the newest pixels of each area.
    let patches: Vec<_> = state.patches.drain(..).collect();
    assert_eq!((state.frames, state.coalesced_updates), (3, 2));
    let summary: Vec<_> = patches
        .iter()
        .map(|p| (p.x, p.y, p.w, p.h, p.pixels[99].r()))
        .collect();
    assert_eq!(summary, [(0, 0, 10, 10, 1), (1990, 990, 10, 10, 3)]);
    drop(state);
    // A hidden window takes nothing for a long time: the waiting pixels stay limited.
    for i in 0..400_u32 {
        let (x, y) = (i * 7919 % 1990, i * 104_729 % 990);
        receive(&mut d, &shared, Cursor::new(dot(x as u16, y as u16, 9))).unwrap();
    }
    let state = shared.lock().unwrap();
    let waiting: usize = state.patches.iter().map(|p| p.pixels.len()).sum();
    assert!(waiting <= 2 * 2000 * 1000, "{waiting}");
}
#[test]
fn a_slow_update_is_shown_while_it_arrives() {
    let shared = std::sync::Arc::new(std::sync::Mutex::new(rfb::Shared::default()));
    let fill = |y| ([0, y, 8, 2], 7, vec![0x80, 5, 5, 5]);
    let message = update(&[fill(0), fill(2)]);
    // Everything but the last color arrives after a pause.
    struct Slow<'a>(Cursor<Vec<u8>>, &'a std::sync::Mutex<rfb::Shared>, bool);
    impl Read for Slow<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            match self.0.position() {
                4 => thread::sleep(Duration::from_millis(120)),
                20.. if !self.2 => {
                    self.2 = true;
                    let state = self.1.lock().unwrap();
                    assert_eq!((state.patches.len(), state.frames), (1, 0));
                    assert_eq!(state.patches[0].h, 2);
                }
                _ => {}
            }
            self.0.read(buffer)
        }
    }
    let mut slow = Slow(Cursor::new(message), &shared, false);
    receive(&mut Decoder::new(8, 4).unwrap(), &shared, &mut slow).unwrap();
    assert!(slow.2);
    assert_eq!(shared.lock().unwrap().frames, 1);
}
#[test]
fn continuous_updates_and_fences_are_negotiated() {
    let mut d = Decoder::new(8, 4).unwrap();
    let shared = Default::default();
    let mut send = |message: Vec<u8>| receive(&mut d, &shared, Cursor::new(message)).unwrap();
    // The server asks for an answer with all the flags it knows: only the ordering ones return.
    let fence = |flags: u32, payload: &[u8]| {
        let mut message = vec![248, 0, 0, 0];
        message.extend(flags.to_be_bytes());
        message.push(payload.len() as u8);
        message.extend(payload);
        message
    };
    assert_eq!(send(fence(0x8000_0007, b"time")), fence(3, b"time"));
    assert_eq!(send(fence(3, b"time")), b"");
    // Until the server offers continuous updates every update asks for the next one.
    let still = update(&[]);
    assert_eq!(send(still.clone()), request(8, 4, true));
    assert_eq!(send(vec![150]), [150, 1, 0, 0, 0, 0, 0, 8, 0, 4]);
    assert_eq!(send(still.clone()), b"");
    // The server ended them: back to requests.
    assert_eq!(send(vec![150]), request(8, 4, true));
    assert_eq!(send(still), request(8, 4, true));
    for quality in [Quality::Sharp, Quality::Balanced, Quality::Fluid] {
        let encodings = quality.encodings();
        assert!(encodings.contains(&-312) && encodings.contains(&-313));
    }
}
#[test]
fn only_a_better_quality_needs_the_whole_screen_again() {
    use Quality::*;
    assert!(Sharp.is_sharper_than(Balanced) && Balanced.is_sharper_than(Fluid));
    assert!(!Fluid.is_sharper_than(Sharp) && !Sharp.is_sharper_than(Sharp));
}
