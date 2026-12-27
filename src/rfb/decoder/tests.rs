use super::*;
use std::{io::Cursor, sync::mpsc};

fn fill_packet(x: u16, y: u16, w: u16, h: u16, color: [u8; 3]) -> Vec<u8> {
    let mut data = vec![0, 0, 0, 1];
    for v in [x, y, w, h] {
        data.extend(v.to_be_bytes());
    }
    data.extend(7_i32.to_be_bytes());
    data.extend([0x80, color[0], color[1], color[2]]);
    data
}

#[test]
fn pending_updates_keep_latest_pixels_and_undelivered_dirty_regions() {
    let mut decoder = Decoder::new(8, 4).unwrap();
    let shared = Arc::new(Mutex::new(Shared::default()));
    let (tx, _rx) = mpsc::channel();
    let ctx = egui::Context::default();
    for data in [
        fill_packet(1, 1, 1, 1, [10, 20, 30]),
        fill_packet(3, 1, 1, 1, [40, 50, 60]),
        fill_packet(1, 1, 1, 1, [70, 80, 90]),
    ] {
        decoder
            .message(&mut Cursor::new(data), &shared, &tx, &ctx, false)
            .unwrap();
    }
    let state = shared.lock().unwrap();
    assert_eq!(state.patches.len(), 1);
    assert_eq!(state.coalesced_updates, 2);
    let patch = &state.patches[0];
    assert_eq!((patch.x, patch.y, patch.w, patch.h), (1, 1, 3, 1));
    assert_eq!(patch.pixels[0], egui::Color32::from_rgb(70, 80, 90));
    assert_eq!(patch.pixels[1], egui::Color32::BLACK);
    assert_eq!(patch.pixels[2], egui::Color32::from_rgb(40, 50, 60));
}

#[test]
fn next_update_is_requested_before_reading_pixel_payload() {
    struct CheckedReader<'a> {
        bytes: Cursor<Vec<u8>>,
        requests: &'a mpsc::Receiver<Command>,
        checked: bool,
    }
    impl Read for CheckedReader<'_> {
        fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
            if self.bytes.position() >= 4 && !self.checked {
                assert!(
                    matches!(self.requests.try_recv(), Ok(Command::Bytes(bytes)) if bytes == request(8, 4, true))
                );
                self.checked = true;
            }
            self.bytes.read(data)
        }
    }
    let mut decoder = Decoder::new(8, 4).unwrap();
    let shared = Arc::new(Mutex::new(Shared::default()));
    let (tx, rx) = mpsc::channel();
    let mut reader = CheckedReader {
        bytes: Cursor::new(fill_packet(0, 0, 1, 1, [10, 20, 30])),
        requests: &rx,
        checked: false,
    };
    decoder
        .message(&mut reader, &shared, &tx, &egui::Context::default(), false)
        .unwrap();
    assert!(reader.checked);
    assert!(rx.try_recv().is_err());
}

#[test]
fn continuous_updates_activate_only_after_server_ack_and_resize_the_region() {
    let mut decoder = Decoder::new(8, 4).unwrap();
    let shared = Arc::new(Mutex::new(Shared::default()));
    let (tx, rx) = mpsc::channel();
    let ctx = egui::Context::default();
    assert!(!decoder.continuous);
    decoder
        .message(&mut Cursor::new(vec![150]), &shared, &tx, &ctx, false)
        .unwrap();
    assert!(
        matches!(rx.try_recv(), Ok(Command::Bytes(bytes)) if bytes == continuous_updates(8, 4))
    );
    assert!(shared.lock().unwrap().continuous);
    decoder
        .message(
            &mut Cursor::new(fill_packet(0, 0, 1, 1, [1, 2, 3])),
            &shared,
            &tx,
            &ctx,
            false,
        )
        .unwrap();
    assert!(rx.try_recv().is_err());
    let mut resize = vec![0, 0, 0, 1];
    for v in [0_u16, 0, 3, 2] {
        resize.extend(v.to_be_bytes());
    }
    resize.extend((-223_i32).to_be_bytes());
    decoder
        .message(&mut Cursor::new(resize), &shared, &tx, &ctx, false)
        .unwrap();
    assert!(
        matches!(rx.try_recv(), Ok(Command::Bytes(bytes)) if bytes == continuous_updates(3, 2))
    );
    assert!(matches!(rx.try_recv(), Ok(Command::Refresh(3, 2))));
    let state = shared.lock().unwrap();
    assert_eq!((state.width, state.height), (3, 2));
    assert_eq!(state.patches[0].pixels.len(), 6);
    drop(state);
    decoder
        .message(&mut Cursor::new(vec![150]), &shared, &tx, &ctx, false)
        .unwrap();
    assert!(!decoder.continuous);
    assert!(matches!(rx.try_recv(), Ok(Command::Bytes(bytes)) if bytes == request(3, 2, true)));
}

#[test]
#[ignore = "manual release CPU benchmark; excludes TCP and GPU"]
fn benchmark_frame_pipeline() {
    for (w, h) in [(1920, 1080), (3840, 2160)] {
        let mut packet = vec![0, 0, 0, 1];
        for value in [0_u16, 0, w as u16, h as u16] {
            packet.extend(value.to_be_bytes());
        }
        packet.extend(0_i32.to_be_bytes());
        packet.extend([30, 80, 130, 0].repeat(w * h));
        let mut decoder = Decoder::new(w, h).unwrap();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (tx, rx) = mpsc::channel();
        let ctx = egui::Context::default();
        let mut samples = vec![];
        let mut prepare = vec![];
        for i in 0..95 {
            let start = std::time::Instant::now();
            decoder
                .message(&mut Cursor::new(&packet), &shared, &tx, &ctx, false)
                .unwrap();
            let patches = shared.lock().unwrap().patches.drain(..).collect::<Vec<_>>();
            let ui_start = std::time::Instant::now();
            for patch in patches {
                std::hint::black_box(patch.into_image());
            }
            let ui_ms = ui_start.elapsed().as_secs_f64() * 1000.;
            for command in rx.try_iter() {
                std::hint::black_box(command);
            }
            let ms = start.elapsed().as_secs_f64() * 1000.;
            if i >= 5 {
                samples.push(ms);
                prepare.push(ui_ms);
            }
        }
        samples.sort_by(f64::total_cmp);
        prepare.sort_by(f64::total_cmp);
        println!(
            "{}",
            serde_json::json!({ "size": [w,h], "samples": samples.len(), "cpu_pipeline_p50_ms": samples[45], "cpu_pipeline_p95_ms": samples[85], "ui_prepare_p95_ms": prepare[85], "scope": "Raw decode + publish + UI image preparation; RAM input; no network/GPU" })
        );
    }
}
