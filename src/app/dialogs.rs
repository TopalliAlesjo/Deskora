//! Help window and short notices.
use super::*;

impl App {
    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        if self.help {
            let help = egui::Modal::new(egui::Id::new("connection_help"))
                .backdrop_color(Color32::from_black_alpha(45))
                .frame(
                    egui::Frame::new()
                        .fill(Color32::WHITE)
                        .corner_radius(24)
                        .shadow(shadow(60, 48, 16))
                        .inner_margin(26),
                )
                .show(ctx, |ui| {
                    ui.set_width(344.);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Image::new(&self.brand_icon)
                                .fit_to_exact_size(Vec2::splat(32.))
                                .alt_text("Icona Deskora"),
                        );
                        ui.label(emphasis("Deskora", 20.));
                    });
                    ui.add_space(8.);
                    ui.label(emphasis("Come collegarti", 23.));
                    ui.add_space(12.);
                    ui.label(emphasis("Sul computer remoto", 15.));
                    ui.label("Avvia un server VNC e tieni pronti indirizzo e password.");
                    ui.add_space(6.);
                    ui.label(emphasis("In questa finestra", 15.));
                    ui.label("Inserisci l’indirizzo e la password, poi premi Connetti.");
                    ui.add_space(6.);
                    ui.separator();
                    ui.label(
                        RichText::new(
                            "Usa una rete fidata o una VPN: VNC classico non cifra la connessione.",
                        )
                        .size(13.)
                        .color(MUTED),
                    );
                    egui::CollapsingHeader::new("Porte e scorciatoie").show(ui, |ui| {
                        ui.label("Porta standard: 5900. Puoi cambiarla in Opzioni.");
                        ui.label("Ctrl+Alt+Maiusc+F: attiva o chiude lo schermo intero.");
                        ui.label("A schermo intero la barra torna fermando il mouse al centro del bordo superiore.");
                    });
                    ui.add_space(8.);
                    if primary(ui, "Ho capito", ui.available_width()).clicked() {
                        ui.close();
                    }
                });
            if help.should_close() {
                self.help = false;
            }
        }
        if let Some(notice) = self.notice.clone() {
            egui::Area::new("notice".into())
                .anchor(egui::Align2::CENTER_BOTTOM, [0., -48.])
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(Color32::WHITE)
                        .corner_radius(16)
                        .shadow(shadow(60, 32, 10))
                        .inner_margin(14)
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(notice);
                                if quiet_button(ui, "Chiudi", ACCENT).clicked() {
                                    self.notice = None;
                                }
                            });
                        });
                });
        }
    }
}
