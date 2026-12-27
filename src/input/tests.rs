use crate::{input, rfb};
use eframe::egui;

fn key_event(key: egui::Key, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed,
        repeat: false,
        modifiers,
    }
}
#[test]
fn printable_key_is_held_and_released_after_shift_changes() {
    let mut kb = input::RemoteKeyboard::default();
    let shift = egui::Modifiers::SHIFT;
    let packets = kb.translate(
        &[
            key_event(egui::Key::A, true, shift),
            egui::Event::Text("A".into()),
        ],
        shift,
        true,
    );
    assert_eq!(packets, vec![rfb::key(0xffe1, true), rfb::key(65, true)]);
    let packets = kb.translate(
        &[key_event(egui::Key::A, false, egui::Modifiers::NONE)],
        egui::Modifiers::NONE,
        true,
    );
    assert!(packets.contains(&rfb::key(65, false)));
    assert!(packets.contains(&rfb::key(0xffe1, false)));
    assert!(kb.release().is_empty());
}
#[test]
fn repeat_and_focus_loss_do_not_leave_keys_pressed() {
    let mut kb = input::RemoteKeyboard::default();
    let events = [
        key_event(egui::Key::W, true, egui::Modifiers::NONE),
        egui::Event::Text("w".into()),
    ];
    assert_eq!(
        kb.translate(&events, egui::Modifiers::NONE, true),
        vec![rfb::key(119, true)]
    );
    assert_eq!(
        kb.translate(&events, egui::Modifiers::NONE, true),
        vec![rfb::key(119, true)]
    );
    assert_eq!(kb.release(), vec![rfb::key(119, false)]);
    assert!(kb.release().is_empty());
}
#[test]
fn clipboard_shortcuts_and_unicode_survive_native_event_translation() {
    let mut kb = input::RemoteKeyboard::default();
    for (event, letter) in [
        (egui::Event::Copy, b'c'),
        (egui::Event::Cut, b'x'),
        (egui::Event::Paste("secret local text".into()), b'v'),
    ] {
        let p = kb.translate(&[event], egui::Modifiers::NONE, false);
        assert_eq!(
            p,
            vec![
                rfb::key(0xffe3, true),
                rfb::key(letter as u32, true),
                rfb::key(letter as u32, false),
                rfb::key(0xffe3, false)
            ]
        );
        assert!(!p.iter().any(|p| p[0] == 6));
    }
    let p = kb.translate(
        &[egui::Event::Text("€".into())],
        egui::Modifiers::NONE,
        true,
    );
    assert_eq!(
        p,
        vec![rfb::key(0x010020ac, true), rfb::key(0x010020ac, false)]
    );
}
#[test]
fn wheel_respects_units_accumulates_points_and_keeps_both_axes() {
    use egui::{MouseWheelUnit as Unit, Vec2};
    let viewport = Vec2::new(1920., 1080.);
    let mut wheel = input::RemoteWheel::default();
    let line = wheel.translate((Unit::Line, Vec2::new(0., -3.)), viewport, 3., (50, 60), 1);
    assert_eq!(line.len(), 9 * 12); // Three native lines at 3×, not one forced step.
    for pair in line.as_chunks::<12>().0 {
        assert_eq!(&pair[..6], rfb::pointer(50, 60, 1 | 16));
        assert_eq!(&pair[6..], rfb::pointer(50, 60, 1));
    }
    wheel.reset();
    for _ in 0..3 {
        assert!(
            wheel
                .translate((Unit::Point, Vec2::new(0., 5.)), viewport, 1., (0, 0), 0)
                .is_empty()
        );
    }
    assert_eq!(
        wheel
            .translate((Unit::Point, Vec2::new(0., 5.)), viewport, 1., (0, 0), 0)
            .len(),
        12
    );
    wheel.reset();
    let both = wheel.translate((Unit::Line, Vec2::new(1., -1.)), viewport, 1., (2, 3), 4);
    assert_eq!(both.len(), 24);
    assert_eq!(both[1], 16 | 4);
    assert_eq!(both[13], 32 | 4);
    assert!(
        wheel
            .translate((Unit::Point, Vec2::ZERO), viewport, 1., (0, 0), 0)
            .is_empty()
    );
    assert!(
        wheel
            .translate(
                (Unit::Point, Vec2::new(f32::NAN, 2.)),
                viewport,
                1.,
                (0, 0),
                0
            )
            .is_empty()
    );
    assert_eq!(
        wheel
            .translate((Unit::Page, Vec2::new(0., 1.)), viewport, 1., (0, 0), 0)
            .len(),
        54 * 12
    );
    wheel.reset();
    assert_eq!(
        wheel
            .translate((Unit::Line, Vec2::new(0., 3.)), viewport, 20., (0, 0), 0)
            .len(),
        60 * 12
    );
    wheel.reset();
    assert_eq!(
        wheel
            .translate((Unit::Line, Vec2::new(0., 1e9)), viewport, 8., (0, 0), 0)
            .len(),
        64 * 12
    );
}

#[test]
fn shortcuts_with_signs_reach_the_remote_computer() {
    let ctrl = egui::Modifiers::CTRL;
    for (key, symbol) in [
        (egui::Key::Num0, b'0'),
        (egui::Key::Plus, b'+'),
        (egui::Key::Minus, b'-'),
        (egui::Key::Space, b' '),
        (egui::Key::Comma, b','),
        (egui::Key::OpenBracket, b'['),
    ] {
        let mut kb = input::RemoteKeyboard::default();
        let packets = kb.translate(
            &[key_event(key, true, ctrl), key_event(key, false, ctrl)],
            ctrl,
            true,
        );
        assert_eq!(
            packets,
            vec![
                rfb::key(0xffe3, true),
                rfb::key(symbol as u32, true),
                rfb::key(symbol as u32, false)
            ]
        );
    }
}
#[test]
fn paste_without_local_text_still_reaches_the_remote_computer_once() {
    let (ctrl, none) = (egui::Modifiers::CTRL, egui::Modifiers::NONE);
    let v = |packets: &[Vec<u8>]| {
        packets
            .iter()
            .filter(|p| **p == rfb::key(b'v' as u32, true))
            .count()
    };
    let release = [key_event(egui::Key::V, false, none)];
    // Ctrl may be released before V.
    let mut kb = input::RemoteKeyboard::default();
    kb.translate(&[], ctrl, true);
    assert_eq!(v(&kb.translate(&release, none, true)), 1);
    assert_eq!(v(&kb.translate(&release, none, true)), 0);
    // With text the paste event has already done it.
    kb.translate(&[egui::Event::Paste("text".into())], ctrl, true);
    assert_eq!(v(&kb.translate(&release, none, true)), 0);
    // A normal letter is typed once.
    let typed = [
        key_event(egui::Key::V, true, none),
        egui::Event::Text("v".into()),
        key_event(egui::Key::V, false, none),
    ];
    kb.translate(&[], ctrl, true);
    assert_eq!(v(&kb.translate(&typed, none, true)), 1);
}
