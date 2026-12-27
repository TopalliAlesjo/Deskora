//! Sends mouse and keyboard to the remote computer.
use super::*;

impl App {
    pub(super) fn release_input(&mut self) {
        self.wheel.reset();
        let mut releases = self.keyboard.release().concat();
        if let Some(s) = &self.session {
            if self.pointer_mask != 0 {
                releases.extend(rfb::pointer(self.last_pointer.0, self.last_pointer.1, 0));
            }
            if !releases.is_empty() {
                s.send(releases);
            }
        }
        self.pointer_mask = 0;
    }
    pub(super) fn remote_input(
        &mut self,
        ctx: &egui::Context,
        response: &egui::Response,
        w: usize,
        h: usize,
    ) {
        let Some(s) = &self.session else {
            return;
        };
        let events = ctx.input(|i| i.events.clone());
        let hovered = response.hovered();
        if self.remote_focus {
            ctx.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
        }
        let position = |p: egui::Pos2| -> (u16, u16) {
            (
                ((p.x - response.rect.left()) / response.rect.width() * w as f32)
                    .clamp(0., w.saturating_sub(1) as f32) as u16,
                ((p.y - response.rect.top()) / response.rect.height() * h as f32)
                    .clamp(0., h.saturating_sub(1) as f32) as u16,
            )
        };
        let mut outbound = Vec::new();
        if self.remote_focus {
            let current = ctx.input(|i| i.modifiers);
            for packet in self
                .keyboard
                .translate(&events, current, self.prefs.clipboard)
            {
                outbound.extend(packet);
            }
        }
        let mut pending_move = None;
        for event in events {
            if !matches!(event, egui::Event::PointerMoved(_))
                && let Some((x, y)) = pending_move.take()
            {
                outbound.extend(rfb::pointer(x, y, self.pointer_mask));
            }
            match event {
                egui::Event::PointerMoved(p) if hovered || self.pointer_mask != 0 => {
                    let (x, y) = position(p);
                    self.last_pointer = (x, y);
                    pending_move = Some((x, y));
                }
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    ..
                } if hovered || self.pointer_mask != 0 => {
                    let bit = match button {
                        egui::PointerButton::Primary => 1,
                        egui::PointerButton::Middle => 2,
                        egui::PointerButton::Secondary => 4,
                        _ => 0,
                    };
                    if pressed {
                        self.pointer_mask |= bit;
                    } else {
                        self.pointer_mask &= !bit;
                    }
                    let (x, y) = position(pos);
                    self.last_pointer = (x, y);
                    outbound.extend(rfb::pointer(x, y, self.pointer_mask));
                }
                egui::Event::MouseWheel { unit, delta, .. } if hovered => {
                    if let Some(p) = ctx.pointer_hover_pos() {
                        self.last_pointer = position(p);
                    }
                    let bytes = self.wheel.translate(
                        (unit, delta),
                        response.rect.size(),
                        self.prefs.wheel_speed,
                        self.last_pointer,
                        self.pointer_mask,
                    );
                    outbound.extend(bytes);
                }
                _ => {}
            }
        }
        if let Some((x, y)) = pending_move {
            outbound.extend(rfb::pointer(x, y, self.pointer_mask));
        }
        if !outbound.is_empty() {
            s.send(outbound);
        }
    }
}
