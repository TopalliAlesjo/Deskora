//! Colors, text styles and fonts.
use crate::widgets::{CONTROL_LINE, emphasis_family, shadow};
use eframe::egui::{self, Color32, CornerRadius, Stroke, Vec2};

pub const INK: Color32 = Color32::from_rgb(13, 30, 65);
pub const MUTED: Color32 = Color32::from_rgb(82, 99, 128);
pub const ACCENT: Color32 = Color32::from_rgb(0, 74, 204);
pub const LINE: Color32 = Color32::from_rgb(216, 225, 241);
pub const BG: Color32 = Color32::from_rgb(246, 248, 252);
pub const OK: Color32 = Color32::from_rgb(15, 122, 82);
pub const SOFT: Color32 = Color32::from_rgb(233, 240, 253);

pub fn brand_image(bytes: &[u8]) -> egui::ColorImage {
    let image = image::load_from_memory(bytes)
        .expect("Deskora brand asset must be a valid PNG")
        .into_rgba8();
    egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    )
}

pub fn apply(ctx: &egui::Context) {
    // Ctrl with +, - and 0 belongs to the remote computer.
    ctx.options_mut(|options| options.zoom_with_keyboard = false);
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::light();
    style.visuals.panel_fill = BG;
    style.visuals.window_fill = Color32::WHITE;
    style.visuals.override_text_color = Some(INK);
    style.visuals.faint_bg_color = SOFT;
    style.visuals.extreme_bg_color = Color32::WHITE;
    style.visuals.hyperlink_color = ACCENT;
    style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, MUTED);
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    style.visuals.widgets.inactive.bg_fill = Color32::WHITE;
    style.visuals.widgets.inactive.weak_bg_fill = Color32::WHITE;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, CONTROL_LINE);
    style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.5_f32, INK);
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.5_f32, ACCENT);
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, ACCENT);
    style.visuals.widgets.active.bg_stroke = Stroke::new(2.0_f32, ACCENT);
    style.visuals.widgets.active.fg_stroke = Stroke::new(2.0_f32, ACCENT);
    style.visuals.widgets.hovered.weak_bg_fill = SOFT;
    style.visuals.widgets.active.weak_bg_fill = Color32::from_rgb(216, 230, 255);
    style.visuals.selection.bg_fill = Color32::from_rgb(202, 220, 255);
    style.visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    for v in [
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
    ] {
        v.corner_radius = CornerRadius::same(12);
        v.expansion = 0.;
    }
    style.visuals.window_corner_radius = CornerRadius::same(20);
    style.visuals.menu_corner_radius = CornerRadius::same(16);
    style.visuals.window_stroke = Stroke::new(1.0_f32, LINE);
    style.visuals.window_shadow = shadow(50, 40, 12);
    style.visuals.popup_shadow = shadow(40, 28, 8);
    style.animation_time = if crate::platform::animations_enabled() {
        0.2
    } else {
        0.
    };
    style.spacing.item_spacing = Vec2::new(10., 10.);
    style.spacing.button_padding = Vec2::new(12., 8.);
    style.spacing.interact_size = Vec2::new(36., 36.);
    style.spacing.scroll = egui::style::ScrollStyle::floating();
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(15.));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(15.));
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(13.));
    ctx.set_style(style);
    if let Ok(font) = std::fs::read("C:/Windows/Fonts/segoeui.ttf") {
        let mut fonts = egui::FontDefinitions::default();
        fonts
            .font_data
            .insert("system".into(), egui::FontData::from_owned(font).into());
        fonts
            .families
            .get_mut(&egui::FontFamily::Proportional)
            .unwrap()
            .insert(0, "system".into());
        let mut emphasis_fonts = fonts.families[&egui::FontFamily::Proportional].clone();
        if let Ok(font) = std::fs::read("C:/Windows/Fonts/seguisb.ttf") {
            fonts
                .font_data
                .insert("semibold".into(), egui::FontData::from_owned(font).into());
            emphasis_fonts.insert(0, "semibold".into());
        }
        fonts.families.insert(emphasis_family(), emphasis_fonts);
        ctx.set_fonts(fonts);
    } else {
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(
            emphasis_family(),
            fonts.families[&egui::FontFamily::Proportional].clone(),
        );
        ctx.set_fonts(fonts);
    }
}
