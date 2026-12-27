//! Retains pressed keys until release, including when modifiers change first.
use crate::rfb;
use eframe::egui::{self, Event, Key, Modifiers};
use std::collections::HashMap;

/// Converts native line/point/page deltas into RFB wheel press/release pairs.
#[derive(Default)]
pub struct RemoteWheel {
    remainder: eframe::egui::Vec2,
}
impl RemoteWheel {
    pub fn reset(&mut self) {
        self.remainder = eframe::egui::Vec2::ZERO;
    }

    pub fn translate(
        &mut self,
        event: (eframe::egui::MouseWheelUnit, eframe::egui::Vec2),
        viewport: eframe::egui::Vec2,
        speed: f32,
        position: (u16, u16),
        held: u8,
    ) -> Vec<u8> {
        use eframe::egui::MouseWheelUnit;
        let (unit, delta) = event;
        if !delta.is_finite() || delta == eframe::egui::Vec2::ZERO {
            return vec![];
        }
        let factor = match unit {
            MouseWheelUnit::Line => eframe::egui::Vec2::splat(1.),
            MouseWheelUnit::Point => eframe::egui::Vec2::splat(1. / 20.),
            MouseWheelUnit::Page => viewport / 20.,
        };
        let speed = if speed.is_finite() {
            speed.clamp(0.25, 32.)
        } else {
            3.
        };
        self.remainder += delta * factor * speed;
        let mut bytes = Vec::new();
        for (axis, positive, negative) in [(1, 8, 16), (0, 32, 64)] {
            let value = self.remainder[axis];
            let count = value.abs().trunc().min(64.) as usize;
            if count == 0 {
                continue;
            }
            self.remainder[axis] = if value.abs() > 64. {
                0.
            } else {
                value - count as f32 * value.signum()
            };
            let bit = if value > 0. { positive } else { negative };
            for _ in 0..count {
                bytes.extend(rfb::pointer(position.0, position.1, held | bit));
                bytes.extend(rfb::pointer(position.0, position.1, held));
            }
        }
        bytes
    }
}

#[derive(Default)]
pub struct RemoteKeyboard {
    held: HashMap<Key, u32>,
    modifiers: [bool; 3],
    pending: Option<Key>,
    /// Ctrl was pressed since the last V.
    ctrl_used: bool,
    /// The current press of V already arrived as a paste.
    pasted: bool,
}
impl RemoteKeyboard {
    fn sync(&mut self, m: Modifiers, out: &mut Vec<Vec<u8>>) {
        self.ctrl_used |= m.ctrl;
        for (i, down) in [m.shift, m.ctrl, m.alt].into_iter().enumerate() {
            if down != self.modifiers[i] {
                out.push(rfb::key([0xffe1, 0xffe3, 0xffe9][i], down));
                self.modifiers[i] = down;
            }
        }
    }
    fn shortcut(&self, key: u32, out: &mut Vec<Vec<u8>>) {
        if !self.modifiers[1] {
            out.push(rfb::key(0xffe3, true));
        }
        out.push(rfb::key(key, true));
        out.push(rfb::key(key, false));
        if !self.modifiers[1] {
            out.push(rfb::key(0xffe3, false));
        }
    }
    pub fn translate(
        &mut self,
        events: &[Event],
        current: Modifiers,
        clipboard: bool,
    ) -> Vec<Vec<u8>> {
        let mut out = vec![];
        self.sync(current, &mut out);
        for event in events {
            match event {
                Event::Key {
                    key,
                    pressed,
                    modifiers,
                    ..
                } => {
                    self.sync(*modifiers, &mut out);
                    if !pressed {
                        let held = self.held.remove(key);
                        if let Some(symbol) = held {
                            out.push(rfb::key(symbol, false));
                        }
                        let pending = self.pending == Some(*key);
                        if pending {
                            self.pending = None;
                        }
                        if *key == Key::V {
                            // Ctrl+V without local text (an image, for example) produces no
                            // event when pressed: the remote computer may still have to paste.
                            if held.is_none() && !pending && self.ctrl_used && !self.pasted {
                                self.shortcut(b'v' as u32, &mut out);
                            }
                            self.pasted = false;
                            self.ctrl_used = modifiers.ctrl;
                        }
                    } else if let Some(symbol) = self.held.get(key) {
                        if keysym(*key, *modifiers).is_some() {
                            out.push(rfb::key(*symbol, true));
                            self.pending = None;
                        } else {
                            self.pending = Some(*key);
                        }
                    } else if let Some(symbol) = keysym(*key, *modifiers) {
                        out.push(rfb::key(symbol, true));
                        self.held.insert(*key, symbol);
                        self.pending = None;
                    } else {
                        self.pending = Some(*key);
                    }
                }
                Event::Text(value) => {
                    let mut chars = value.chars().filter(|c| !c.is_control());
                    let first = chars.next();
                    let multi = chars.next().is_some();
                    if let Some(c) = first {
                        if !multi && let Some(key) = self.pending.take() {
                            let symbol = unicode(c);
                            out.push(rfb::key(symbol, true));
                            self.held.insert(key, symbol);
                        } else {
                            for c in value.chars().filter(|c| !c.is_control()) {
                                out.push(rfb::key(unicode(c), true));
                                out.push(rfb::key(unicode(c), false));
                            }
                        }
                    }
                }
                Event::Copy => self.shortcut(b'c' as u32, &mut out),
                Event::Cut => self.shortcut(b'x' as u32, &mut out),
                Event::Paste(value) => {
                    self.pasted = true;
                    if clipboard {
                        out.push(rfb::cut_text(value));
                    }
                    self.shortcut(b'v' as u32, &mut out);
                }
                _ => {}
            }
        }
        self.sync(current, &mut out);
        out
    }
    pub fn release(&mut self) -> Vec<Vec<u8>> {
        let mut out: Vec<_> = self.held.drain().map(|(_, k)| rfb::key(k, false)).collect();
        for (i, down) in self.modifiers.iter_mut().enumerate() {
            if *down {
                out.push(rfb::key([0xffe1, 0xffe3, 0xffe9][i], false));
                *down = false;
            }
        }
        self.pending = None;
        self.pasted = false;
        self.ctrl_used = false;
        out
    }
}
fn unicode(c: char) -> u32 {
    if c as u32 <= 255 {
        c as u32
    } else {
        0x01000000 | c as u32
    }
}

fn keysym(k: egui::Key, m: egui::Modifiers) -> Option<u32> {
    use egui::Key::*;
    Some(match k {
        ArrowLeft => 0xff51,
        ArrowUp => 0xff52,
        ArrowRight => 0xff53,
        ArrowDown => 0xff54,
        Escape => 0xff1b,
        Tab => 0xff09,
        Backspace => 0xff08,
        Enter => 0xff0d,
        Insert => 0xff63,
        Delete => 0xffff,
        Home => 0xff50,
        End => 0xff57,
        PageUp => 0xff55,
        PageDown => 0xff56,
        F1 => 0xffbe,
        F2 => 0xffbf,
        F3 => 0xffc0,
        F4 => 0xffc1,
        F5 => 0xffc2,
        F6 => 0xffc3,
        F7 => 0xffc4,
        F8 => 0xffc5,
        F9 => 0xffc6,
        F10 => 0xffc7,
        F11 => 0xffc8,
        F12 => 0xffc9,
        _ => {
            if m.ctrl || m.alt || m.command {
                // No text event follows a shortcut: letters, digits and signs go as they are.
                let sign = match k {
                    Space => ' ',
                    Comma => ',',
                    Period => '.',
                    Minus => '-',
                    Plus => '+',
                    Equals => '=',
                    Colon => ':',
                    Semicolon => ';',
                    Slash => '/',
                    Backslash => '\\',
                    Pipe => '|',
                    Questionmark => '?',
                    Exclamationmark => '!',
                    OpenBracket => '[',
                    CloseBracket => ']',
                    OpenCurlyBracket => '{',
                    CloseCurlyBracket => '}',
                    Backtick => '`',
                    Quote => '\'',
                    _ => match k.name().as_bytes() {
                        [letter] => letter.to_ascii_lowercase() as char,
                        _ => return None,
                    },
                };
                sign as u32
            } else {
                return None;
            }
        }
    })
}

#[cfg(test)]
mod tests;
