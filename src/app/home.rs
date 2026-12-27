//! Start screen: address, password drawer, options and recent computers.
use super::*;

impl App {
    pub(super) fn home(&mut self, ctx: &egui::Context) {
        // Entrance: the content fades in while rising a few pixels.
        let time = ctx.style().animation_time * 2.;
        let progress = (self.screen_since.elapsed().as_secs_f32() / time.max(0.001)).min(1.);
        if progress < 1. {
            ctx.request_repaint();
        }
        let entrance = egui::emath::easing::cubic_out(progress);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG))
            .show(ctx, |ui| {
                let area = ui.max_rect();
                let mut glow = egui::Mesh::default();
                let bottom = area.top() + 260.;
                for (y, color) in [(area.top(), Color32::from_rgb(214, 228, 255)), (bottom, BG)] {
                    glow.colored_vertex(egui::pos2(area.left(), y), color);
                    glow.colored_vertex(egui::pos2(area.right(), y), color);
                }
                glow.add_triangle(0, 1, 2);
                glow.add_triangle(1, 2, 3);
                ui.painter().add(glow);
                ui.set_opacity(entrance);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let width = (ui.available_width() - 48.).min(440.);
                        let left = ((ui.available_width() - width) * 0.5).max(0.);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.;
                            ui.add_space(left);
                            ui.allocate_ui_with_layout(
                                Vec2::new(width, 0.),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 10.;
                                    ui.set_width(width);
                                    ui.add_space(24. + 14. * (1. - entrance));
                                    self.header(ui);
                                    ui.add_space(12.);
                                    self.connection_form(ui, ctx, width);
                                    ui.add_space(14.);
                                    self.recent_connections(ui);
                                    ui.add_space(24.);
                                },
                            );
                        });
                    });
            });
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add(
                egui::Image::new(&self.brand_icon)
                    .fit_to_exact_size(Vec2::splat(46.))
                    .alt_text("Icona Deskora"),
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                ui.label(emphasis("Deskora", 23.));
                ui.label(
                    RichText::new("Collegati a un computer")
                        .size(14.)
                        .color(MUTED),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if quiet_button(ui, "Aiuto", ACCENT).clicked() {
                    self.help = true;
                }
            });
        });
    }

    /// Opens the password drawer below the address and moves the focus into it.
    pub(super) fn open_password(&mut self, ctx: &egui::Context) {
        self.password_open = true;
        self.remember_password |= self.has_saved_password();
        // The field may not exist yet: focusing it now would crash accessibility tools.
        self.focus_password = true;
        ctx.request_repaint();
    }

    /// A saved password needs no further step; otherwise ask for it.
    fn connect_or_ask(&mut self, ctx: &egui::Context) {
        self.error = None;
        if self.password.is_empty() && self.has_saved_password() {
            self.remember_password = true;
            self.password_open = false;
            self.connect(ctx, false);
        } else {
            self.open_password(ctx);
        }
    }

    fn connection_form(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, width: f32) {
        let busy = self.session.is_some();
        let padding = 20;
        if self.host.trim().is_empty() && !busy {
            self.password_open = false;
        }
        let saved = self.has_saved_password();
        card().inner_margin(padding).show(ui, |ui| {
            ui.set_width((width - 2. * padding as f32).max(200.));
            ui.spacing_mut().item_spacing.y = 8.;
            let mut submit = false;
            let mut proceed = false;
            ui.add_enabled_ui(!busy, |ui| {
                let host_label = ui.label(emphasis("Indirizzo del computer", 14.));
                let host = ui
                    .add_sized(
                        [ui.available_width(), 46.],
                        egui::TextEdit::singleline(&mut self.host)
                            .id(egui::Id::new("remote_address"))
                            .hint_text(RichText::new("es. 192.168.1.10").color(MUTED))
                            .background_color(BG)
                            .font(egui::FontId::proportional(17.))
                            .margin(egui::Margin::symmetric(14, 11)),
                    )
                    .labelled_by(host_label.id);
                if host.changed() {
                    // Another computer: do not carry over the previous choice.
                    self.remember_password = self.has_saved_password();
                }
                if self.frames == 2 && self.args.screenshot.is_none() {
                    host.request_focus();
                }
                proceed |= host.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                let mut drawer = egui::collapsing_header::CollapsingState::load_with_default_open(
                    ctx,
                    egui::Id::new("password_drawer"),
                    false,
                );
                drawer.set_open(self.password_open);
                drawer.show_body_unindented(ui, |ui| {
                    ui.add_space(6.);
                    let password_label = ui
                        .allocate_ui_with_layout(
                            Vec2::new(ui.available_width(), 20.),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                let label = ui.label(emphasis("Password", 14.));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(if saved {
                                                "Salvata e cifrata"
                                            } else {
                                                "Vuota se non richiesta"
                                            })
                                            .size(13.)
                                            .color(MUTED),
                                        );
                                    },
                                );
                                label
                            },
                        )
                        .inner;
                    ui.horizontal(|ui| {
                        let password = ui
                            .add_sized(
                                [ui.available_width() - 48., 46.],
                                egui::TextEdit::singleline(&mut self.password)
                                    .id(egui::Id::new("remote_password"))
                                    .password(!self.show_password)
                                    .hint_text(
                                        RichText::new(if saved {
                                            "••••••••"
                                        } else {
                                            "Password del computer"
                                        })
                                        .color(MUTED),
                                    )
                                    .background_color(BG)
                                    .margin(egui::Margin::symmetric(14, 11)),
                            )
                            .labelled_by(password_label.id);
                        if std::mem::take(&mut self.focus_password) {
                            password.request_focus();
                        }
                        submit |=
                            password.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if visibility_button(ui, self.show_password).clicked() {
                            self.show_password = !self.show_password;
                        }
                    });
                    if toggle(ui, &mut self.remember_password, "Ricorda password")
                        .on_hover_text(
                            "Cifrata da Windows: la può leggere solo il tuo account su questo PC",
                        )
                        .changed()
                        && !self.remember_password
                    {
                        self.forget_password();
                    }
                });
                ui.add_space(6.);
                let label = if busy {
                    "Connessione…"
                } else if self.password_open || saved {
                    "Connetti"
                } else {
                    "Continua"
                };
                if primary(ui, label, ui.available_width()).clicked() {
                    if self.password_open {
                        submit = true;
                    } else {
                        proceed = true;
                    }
                }
            });
            if proceed && !busy {
                if self.host.trim().is_empty() {
                    self.error = Some("Inserisci l’indirizzo del computer.".into());
                    ctx.memory_mut(|m| m.request_focus(egui::Id::new("remote_address")));
                } else {
                    self.connect_or_ask(ctx);
                }
            }
            if submit && !busy {
                self.connect(ctx, false);
            }
            if busy {
                ui.add_space(4.);
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    if let Some(session) = &self.session {
                        ui.label(
                            RichText::new(&rfb::lock(&session.state).status)
                                .size(14.)
                                .color(MUTED),
                        );
                    }
                    if quiet_button(ui, "Annulla", ACCENT).clicked() {
                        self.disconnect(ctx);
                    }
                });
            }
            if let Some(error) = &self.error {
                let message = error.message.as_str();
                let summary = match error.kind {
                    rfb::FailureKind::Unreachable => "Controlla indirizzo, server VNC e rete.",
                    rfb::FailureKind::Rejected => "Accesso rifiutato. Controlla la password VNC.",
                    rfb::FailureKind::Interrupted => "La connessione si è interrotta. Riprova.",
                    rfb::FailureKind::Listening => {
                        "La porta di ascolto non è disponibile. Prova a cambiarla."
                    }
                    rfb::FailureKind::Other => message,
                };
                ui.add_space(4.);
                egui::Frame::new()
                    .fill(Color32::from_rgb(252, 239, 235))
                    .corner_radius(14)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_width((ui.available_width() - 2.).max(100.));
                        ui.label(
                            emphasis("Impossibile collegarsi", 14.)
                                .color(Color32::from_rgb(150, 48, 35)),
                        );
                        ui.label(RichText::new(summary).size(14.));
                        if summary != message {
                            egui::CollapsingHeader::new(
                                RichText::new("Dettagli tecnici").size(13.).color(MUTED),
                            )
                            .show(ui, |ui| {
                                ui.label(RichText::new(message).size(13.));
                            });
                        }
                    });
            }
            ui.add_space(4.);
            ui.separator();
            ui.horizontal(|ui| {
                let label = if self.options {
                    "−  Opzioni"
                } else {
                    "+  Opzioni"
                };
                if quiet_button(ui, label, ACCENT).clicked() {
                    self.options = !self.options;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("Porta {}", self.port_text))
                            .size(13.)
                            .color(MUTED),
                    );
                });
            });
            let mut panel = egui::collapsing_header::CollapsingState::load_with_default_open(
                ctx,
                egui::Id::new("options_panel"),
                false,
            );
            panel.set_open(self.options);
            panel.show_body_unindented(ui, |ui| {
                ui.add_space(8.);
                self.advanced(ui, ctx, busy);
            });
        });
    }

    fn recent_connections(&mut self, ui: &mut egui::Ui) {
        if self.prefs.recent.is_empty() {
            ui.horizontal(|ui| {
                let (icon, _) = ui.allocate_exact_size(Vec2::splat(22.), egui::Sense::hover());
                paint_monitor(ui.painter(), icon.center(), MUTED);
                ui.label(
                    RichText::new("I tuoi computer recenti appariranno qui.")
                        .size(14.)
                        .color(MUTED),
                );
            });
            return;
        }
        let enabled = self.session.is_none();
        ui.horizontal(|ui| {
            ui.label(emphasis("Recenti", 14.).color(MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled_ui(enabled, |ui| quiet_button(ui, "Svuota", MUTED))
                    .inner
                    .on_hover_text("Cancella i computer recenti e le password salvate")
                    .clicked()
                {
                    self.prefs.recent.clear();
                    self.remember_password = false;
                    self.save_recents();
                }
            });
        });
        let recents = self.prefs.recent.clone();
        let mut chosen = None;
        let mut forgotten = None;
        card().inner_margin(6).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            let row_width = ui.available_width();
            for recent in &recents {
                let selected = self.password_open
                    && self.host == recent.host
                    && self.port_text == recent.port.to_string();
                let (rect, response) = ui.allocate_exact_size(
                    Vec2::new(row_width, 52.),
                    if enabled {
                        egui::Sense::click()
                    } else {
                        egui::Sense::hover()
                    },
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        enabled,
                        format!("{} porta {}", recent.host, recent.port),
                    )
                });
                let hovered = enabled && response.hovered();
                let id = egui::Id::new(("recent", &recent.host, recent.port));
                let active = transition(ui.ctx(), id, hovered || selected);
                ui.painter()
                    .rect_filled(rect, 16., mix(Color32::WHITE, SOFT, active));
                if response.has_focus() {
                    ui.painter().rect_stroke(
                        rect,
                        16.,
                        Stroke::new(2.0_f32, ACCENT),
                        egui::StrokeKind::Inside,
                    );
                }
                let color = mix(MUTED, ACCENT, active);
                let mut row = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect.shrink2(Vec2::new(10., 0.)))
                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                );
                let c = row
                    .allocate_exact_size(Vec2::new(14., 20.), egui::Sense::hover())
                    .0
                    .center()
                    + Vec2::new(3. * active - 2., 0.);
                row.painter().line(
                    vec![
                        c + Vec2::new(-2., -5.),
                        c + Vec2::new(3., 0.),
                        c + Vec2::new(-2., 5.),
                    ],
                    Stroke::new(1.8_f32, color),
                );
                if recent.secret.is_some()
                    && lock_button(&mut row, &recent.host, enabled, color).clicked()
                {
                    forgotten = Some(recent.clone());
                }
                row.label(
                    RichText::new(format!("Porta {}", recent.port))
                        .size(13.)
                        .color(MUTED),
                );
                row.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let (tile, _) = ui.allocate_exact_size(Vec2::splat(36.), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(tile, 12., mix(SOFT, Color32::WHITE, active));
                    paint_monitor(ui.painter(), tile.center(), ACCENT);
                    ui.add(
                        egui::Label::new(emphasis(&recent.host, 15.))
                            .truncate()
                            .selectable(false),
                    );
                });
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    chosen = Some(recent.clone());
                }
            }
        });
        if let Some(recent) = chosen {
            self.host = recent.host;
            self.port_text = recent.port.to_string();
            self.password.clear();
            self.remember_password = false;
            self.connect_or_ask(ui.ctx());
        }
        if let Some(recent) = forgotten {
            self.reload_recents();
            for entry in &mut self.prefs.recent {
                if entry.host == recent.host && entry.port == recent.port {
                    entry.secret = None;
                }
            }
            self.remember_password = false;
            self.save_recents();
        }
    }

    fn advanced(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, busy: bool) {
        let before = (
            self.port_text.clone(),
            self.listen_text.clone(),
            self.prefs.quality,
            self.prefs.view_only,
            self.prefs.clipboard,
            self.prefs.shared,
        );
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal(|ui| {
                let label = ui.label(emphasis("Porta", 14.));
                ui.add_sized(
                    [90., 38.],
                    egui::TextEdit::singleline(&mut self.port_text)
                        .char_limit(5)
                        .margin(egui::Margin::symmetric(10, 10)),
                )
                .labelled_by(label.id);
                ui.label(RichText::new("Standard: 5900").size(13.).color(MUTED));
            });
            ui.add_space(8.);
            ui.label(emphasis("Qualità immagine", 14.));
            quality_selector(ui, &mut self.prefs.quality);
            ui.label(
                RichText::new(match self.prefs.quality {
                    Quality::Sharp => "Tutti i dettagli, senza perdita.",
                    Quality::Balanced => "Buon dettaglio, meno dati.",
                    Quality::Fluid => "Compressione leggera, per reti veloci.",
                })
                .size(13.)
                .color(MUTED),
            );
            ui.add_space(6.);
            toggle(ui, &mut self.prefs.view_only, "Sola visione")
                .on_hover_text("Disattiva il controllo di mouse e tastiera");
            toggle(ui, &mut self.prefs.clipboard, "Condividi appunti");
            toggle(ui, &mut self.prefs.shared, "Consenti altre connessioni")
                .on_hover_text("Permetti ad altri viewer di collegarsi allo stesso computer");
            ui.add_space(8.);
            ui.separator();
            egui::CollapsingHeader::new("Connessione in ascolto").show(ui, |ui| {
                ui.label(
                    RichText::new("Il computer remoto si collega a te.")
                        .size(13.)
                        .color(MUTED),
                );
                ui.horizontal_wrapped(|ui| {
                    let label = ui.label("Porta");
                    ui.add_sized(
                        [86., 38.],
                        egui::TextEdit::singleline(&mut self.listen_text)
                            .char_limit(5)
                            .margin(egui::Margin::symmetric(10, 10)),
                    )
                    .labelled_by(label.id);
                    if ui.button("Avvia ascolto").clicked() {
                        self.connect(ctx, true);
                    }
                });
            });
            if quiet_button(ui, "Ripristina opzioni", MUTED).clicked() {
                self.port_text = DEFAULT_PORT.to_string();
                self.listen_text = LISTEN_PORT.to_string();
                self.prefs.quality = Quality::Sharp;
                self.prefs.view_only = false;
                self.prefs.clipboard = true;
                self.prefs.shared = true;
            }
        });
        let after = (
            self.port_text.clone(),
            self.listen_text.clone(),
            self.prefs.quality,
            self.prefs.view_only,
            self.prefs.clipboard,
            self.prefs.shared,
        );
        if before != after {
            self.save_later();
        }
    }
}
