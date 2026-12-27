//! Remote desktop and session toolbar.
use super::*;

fn dropdown_mark(ui: &egui::Ui, response: &egui::Response) {
    let center = response.rect.right_center() - Vec2::new(12., 0.);
    ui.painter().add(egui::Shape::line(
        vec![
            center + Vec2::new(-3., -2.),
            center + Vec2::new(0., 1.),
            center + Vec2::new(3., -2.),
        ],
        Stroke::new(1.5_f32, INK),
    ));
}

const TOOLBAR_HEIGHT: f32 = 44.;

fn toolbar_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::WHITE)
        .inner_margin(egui::Margin::symmetric(12, 6))
}

/// What the toolbar and the options show about the session.
pub(super) struct SessionInfo {
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub encoding: String,
    pub fps: f64,
    pub decode_ms: f64,
    pub coalesced: u64,
    pub continuous: bool,
}
impl SessionInfo {
    fn summary(&self) -> String {
        format!(
            "{} × {} · {}\n{:.1} aggiornamenti/s dal server\nDecodifica ultimo aggiornamento: {:.2} ms\nAggiornamenti accorpati: {}\nFlusso: {}",
            self.width,
            self.height,
            self.encoding,
            self.fps,
            self.decode_ms,
            self.coalesced,
            if self.continuous {
                "continuo"
            } else {
                "richieste anticipate"
            }
        )
    }
}

/// When the full-screen toolbar is visible: at the start, then after resting on the mark at
/// the top center. The delay leaves the remote menu bar, often in the same place, usable.
#[derive(Default)]
pub(super) struct ToolbarReveal {
    started: bool,
    resting_since: Option<Instant>,
    visible_until: Option<Instant>,
}
impl ToolbarReveal {
    const INTRO: Duration = Duration::from_secs(4);
    const REST: Duration = Duration::from_millis(250);
    const LINGER: Duration = Duration::from_millis(700);

    /// Returns the visibility and when to check it again without other events.
    fn update(&mut self, at_mark: bool, in_use: bool, now: Instant) -> (bool, Option<Duration>) {
        if !self.started {
            self.started = true;
            self.visible_until = Some(now + Self::INTRO);
        }
        let mut wait = None;
        if at_mark {
            let rested = now.duration_since(*self.resting_since.get_or_insert(now));
            if rested >= Self::REST {
                self.extend(now);
            } else {
                wait = Some(Self::REST - rested);
            }
        } else {
            self.resting_since = None;
        }
        if in_use && self.visible_until.is_some_and(|until| now < until) {
            self.extend(now);
        }
        match self.visible_until {
            Some(until) if now < until => (true, Some(until - now)),
            _ => (false, wait),
        }
    }
    fn extend(&mut self, now: Instant) {
        self.visible_until = self.visible_until.max(Some(now + Self::LINGER));
    }
}

impl App {
    pub(super) fn desktop(&mut self, ctx: &egui::Context) {
        let info = {
            let state = rfb::lock(&self.session.as_ref().unwrap().state);
            SessionInfo {
                name: state.name.clone(),
                width: state.width,
                height: state.height,
                encoding: state.encoding.clone(),
                fps: self.fps,
                decode_ms: state.decode_ms,
                coalesced: state.coalesced_updates,
                continuous: state.continuous,
            }
        };
        let (w, h) = (info.width, info.height);
        if self.fullscreen {
            self.toolbar_overlay(ctx, &info);
        } else {
            self.reveal = ToolbarReveal::default();
            egui::TopBottomPanel::top("session_toolbar")
                .frame(toolbar_frame())
                .show(ctx, |ui| self.toolbar(ui, &info));
        }
        if self.session.is_none() {
            return;
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(25, 31, 33))
                    .inner_margin(0),
            )
            .show(ctx, |ui| {
                let Some(texture) = self.texture.as_ref().map(|t| t.id()) else {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new("In arrivo il primo schermo…").color(Color32::WHITE),
                        );
                    });
                    return;
                };
                // The first image fades in over the dark background.
                let time = ui.style().animation_time * 1.5;
                let shown = self
                    .first_image_at
                    .map_or(1., |at| at.elapsed().as_secs_f32() / time.max(0.001))
                    .min(1.);
                if shown < 1. {
                    ctx.request_repaint();
                }
                let size = self.texture_size;
                let image = |rect: egui::Rect| match &self.scaler {
                    Some(scaler) => scaler.shape(rect, texture, size, shown),
                    None => egui::Shape::image(
                        texture,
                        rect,
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        Color32::WHITE.gamma_multiply(shown),
                    ),
                };
                let native = Vec2::new(w as f32, h as f32);
                let available = ui.available_rect_before_wrap();
                let desired = self.prefs.display_mode.size(native, available.size());
                let response = if self.prefs.display_mode == DisplayMode::Actual {
                    egui::ScrollArea::both()
                        .auto_shrink([false, false])
                        .scroll_source(egui::scroll_area::ScrollSource {
                            scroll_bar: true,
                            drag: false,
                            mouse_wheel: false,
                        })
                        .show(ui, |ui| {
                            let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
                            ui.painter().add(image(rect));
                            ui.interact(
                                rect,
                                egui::Id::new("remote_screen"),
                                egui::Sense::click_and_drag(),
                            )
                        })
                        .inner
                } else {
                    let rect = egui::Rect::from_center_size(available.center(), desired);
                    ui.painter().add(image(rect));
                    ui.interact(
                        rect,
                        egui::Id::new("remote_screen"),
                        egui::Sense::click_and_drag(),
                    )
                };
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Image, true, "Schermo remoto")
                });
                // The keyboard works at once, without clicking the screen first.
                if self.focus_remote && !self.help && !egui::Popup::is_any_open(ctx) {
                    self.focus_remote = false;
                    response.request_focus();
                    self.remote_focus = true;
                }
                if response.clicked() || response.drag_started() {
                    response.request_focus();
                    self.remote_focus = true;
                }
                let focused = response.has_focus() && ctx.input(|i| i.focused);
                if self.remote_focus && !focused {
                    self.release_input();
                }
                self.remote_focus = focused;
                if !self.prefs.view_only {
                    self.remote_input(ctx, &response, w, h);
                }
                if response.hovered()
                    && let Some(cursor) = &self.cursor_texture
                {
                    ctx.set_cursor_icon(egui::CursorIcon::None);
                    if let Some(position) = ctx.pointer_hover_pos() {
                        let scale = response.rect.size() / native;
                        ui.painter().image(
                            cursor.id(),
                            egui::Rect::from_min_size(
                                position - self.cursor_hot * scale,
                                self.cursor_size * scale,
                            ),
                            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                            Color32::WHITE,
                        );
                    }
                }
            });
    }

    /// In full screen the toolbar covers the remote screen only when it is needed.
    fn toolbar_overlay(&mut self, ctx: &egui::Context, info: &SessionInfo) {
        let screen = ctx.content_rect();
        let pointer = ctx.input(|i| i.pointer.latest_pos().filter(|_| !i.pointer.any_down()));
        let handle = egui::Rect::from_min_size(
            egui::pos2(screen.center().x - 110., screen.top()),
            Vec2::new(220., 4.),
        );
        let at_handle = pointer.is_some_and(|p| handle.contains(p));
        let in_use = pointer.is_some_and(|p| p.y < screen.top() + TOOLBAR_HEIGHT)
            || egui::Popup::is_any_open(ctx);
        let (visible, check_again) = self.reveal.update(at_handle, in_use, Instant::now());
        if let Some(delay) = check_again {
            ctx.request_repaint_after(delay);
        }
        let shown = transition(ctx, egui::Id::new("toolbar_reveal"), visible);
        if shown <= 0. {
            let mark = egui::Rect::from_center_size(
                egui::pos2(screen.center().x, screen.top() + 3.),
                Vec2::new(56., 4.),
            );
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::new("toolbar_mark"),
            ));
            painter.rect_filled(mark.expand(1.), 3., Color32::from_black_alpha(70));
            painter.rect_filled(mark, 2., Color32::from_white_alpha(150));
            return;
        }
        egui::Area::new(egui::Id::new("session_toolbar_overlay"))
            .order(egui::Order::Foreground)
            .constrain(false)
            .fixed_pos(screen.min - Vec2::new(0., (1. - shown) * TOOLBAR_HEIGHT))
            .show(ctx, |ui| {
                toolbar_frame().show(ui, |ui| {
                    ui.set_width(screen.width() - 24.);
                    self.toolbar(ui, info);
                });
            });
    }
    fn toolbar(&mut self, ui: &mut egui::Ui, info: &SessionInfo) {
        let ctx = &ui.ctx().clone();
        let (w, h) = (info.width, info.height);
        let diagnostics = info.summary();
        let wide = ui.available_width() >= 900.;
        let show_status_text = ui.available_width() >= 680.;
        let right_width = if wide {
            235.
        } else if show_status_text {
            136.
        } else {
            70.
        };
        let left_width = (ui.available_width() - right_width - 8.).max(100.);
        ui.spacing_mut().item_spacing = Vec2::new(8., 4.);
        ui.spacing_mut().interact_size.y = 32.;
        ui.spacing_mut().button_padding = Vec2::new(10., 6.);
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = BG;
        for state in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
            &mut widgets.open,
        ] {
            state.bg_stroke = Stroke::NONE;
            state.corner_radius = CornerRadius::same(12);
        }
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(left_width, 32.),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let name_width = if wide {
                        152.
                    } else {
                        (left_width - 284.).clamp(50., 120.)
                    };
                    ui.add_sized(
                        [name_width, 32.],
                        egui::Label::new(emphasis(&info.name, 14.)).truncate(),
                    )
                    .on_hover_text(&info.name);
                    ui.separator();
                    let display_button = ui
                        .menu_button(format!("{}    ", self.prefs.display_mode.label()), |ui| {
                            for (mode, label) in [
                                (DisplayMode::Fill, "Riempi finestra"),
                                (DisplayMode::Fit, "Mantieni proporzioni"),
                                (DisplayMode::Actual, "Dimensione originale · 100%"),
                            ] {
                                if ui
                                    .selectable_value(&mut self.prefs.display_mode, mode, label)
                                    .clicked()
                                {
                                    self.save_later();
                                    self.focus_remote = true;
                                    ui.close();
                                }
                            }
                        })
                        .response
                        .on_hover_text("Dimensioni dello schermo remoto");
                    dropdown_mark(ui, &display_button);
                    let options_open =
                        egui::Popup::is_id_open(ctx, egui::Id::new(session_options::POPUP_ID));
                    let options_button =
                        ui.add(egui::Button::new("Opzioni    ").selected(options_open));
                    dropdown_mark(ui, &options_button);
                    self.session_options(ctx, &options_button, info);
                    let fullscreen = if wide {
                        if self.fullscreen {
                            "Esci da schermo intero"
                        } else {
                            "Schermo intero"
                        }
                    } else {
                        "⛶"
                    };
                    let full = ui
                        .add(egui::Button::new(fullscreen).min_size(Vec2::splat(32.)))
                        .on_hover_text("Schermo intero · Ctrl+Alt+Maiusc+F");
                    full.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Schermo intero")
                    });
                    if full.clicked() {
                        self.fullscreen = !self.fullscreen;
                        self.focus_remote = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
                    }
                    let disconnect = ui
                        .add(
                            egui::Button::new(
                                RichText::new(if wide { "Disconnetti" } else { "×" })
                                    .color(Color32::from_rgb(166, 54, 43)),
                            )
                            .fill(Color32::from_rgb(253, 240, 237))
                            .min_size(Vec2::splat(32.)),
                        )
                        .on_hover_text("Disconnetti");
                    disconnect.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Disconnetti")
                    });
                    if disconnect.clicked() {
                        self.disconnect(ctx);
                        self.reset_home();
                    }
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(if wide { "Aiuto" } else { "?" })
                            .min_size(Vec2::splat(32.)),
                    )
                    .on_hover_text("Aiuto")
                    .clicked()
                {
                    self.help = true;
                }
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(8.), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4., OK);
                    if show_status_text {
                        ui.label(RichText::new("Connesso").size(13.).color(OK));
                    }
                })
                .response
                .on_hover_text(&diagnostics);
                if wide {
                    ui.label(RichText::new(format!("{w} × {h}")).size(12.).color(MUTED))
                        .on_hover_text(&diagnostics);
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_screen_toolbar_hides_and_returns_only_on_purpose() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut reveal = ToolbarReveal::default();
        assert!(reveal.update(false, false, at(0)).0);
        assert!(!reveal.update(false, false, at(4100)).0);
        // Using the remote menu bar, or crossing the mark, does not open it.
        assert!(!reveal.update(false, true, at(4200)).0);
        assert!(!reveal.update(true, true, at(4300)).0);
        assert!(!reveal.update(false, true, at(4400)).0);
        // Resting on the mark does, and it stays while in use.
        assert!(!reveal.update(true, true, at(5000)).0);
        assert!(reveal.update(true, true, at(5300)).0);
        assert!(reveal.update(false, true, at(5900)).0);
        assert!(reveal.update(false, false, at(6500)).0);
        assert!(!reveal.update(false, false, at(6700)).0);
    }
}
