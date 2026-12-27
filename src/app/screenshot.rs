//! `--screenshot`: saves one image of the window and exits.
use super::*;

impl App {
    pub(super) fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.args.screenshot.clone() else {
            return;
        };
        for event in ctx.input(|i| i.events.clone()) {
            if let egui::Event::Screenshot { image, .. } = event {
                let mut rgba = Vec::with_capacity(image.pixels.len() * 4);
                for pixel in &image.pixels {
                    rgba.extend_from_slice(&pixel.to_array());
                }
                if let Some(parent) = path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    let _ = std::fs::create_dir_all(parent);
                }
                match image::save_buffer(
                    &path,
                    &rgba,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                ) {
                    Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    Err(e) => {
                        eprintln!("Screenshot: {e}");
                        std::process::exit(2);
                    }
                }
            }
        }
        let ready = self.args.connect.is_none() || self.texture.is_some() || self.error.is_some();
        let visible = ctx.input(|i| {
            i.viewport().minimized != Some(true)
                && i.viewport().inner_rect.is_none_or(|r| r.is_positive())
        });
        if self.frames >= 120 && ready && visible && !self.shot_requested {
            self.shot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        ctx.request_repaint_after(Duration::from_millis(16));
    }
}
