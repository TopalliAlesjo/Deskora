//! Shared look: animated controls, cards and icons.
use crate::{rfb::Quality, theme::*};
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use egui::emath::easing::cubic_out;

pub(super) const CONTROL_LINE: Color32 = Color32::from_rgb(190, 203, 226);
const TRACK: Color32 = Color32::from_rgb(236, 241, 250);
const TRACK_OFF: Color32 = Color32::from_rgb(134, 151, 181);

/// Eased 0..1 transition; instant when Windows animations are off.
pub(super) fn transition(ctx: &egui::Context, id: egui::Id, on: bool) -> f32 {
    let time = ctx.style().animation_time;
    ctx.animate_bool_with_time_and_easing(id, on, time, cubic_out)
}

pub(super) fn mix(from: Color32, to: Color32, t: f32) -> Color32 {
    from.lerp_to_gamma(to, t)
}

pub(super) fn shadow(strength: u8, blur: u8, y: i8) -> egui::Shadow {
    egui::Shadow {
        offset: [0, y],
        blur,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(20, 50, 120, strength),
    }
}

pub(super) fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::WHITE)
        .corner_radius(22)
        .shadow(shadow(24, 28, 8))
}

fn focus_ring(ui: &egui::Ui, response: &egui::Response, rect: egui::Rect, radius: f32) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(3.),
            radius + 3.,
            Stroke::new(2.0_f32, ACCENT),
            egui::StrokeKind::Inside,
        );
    }
}

pub(super) fn primary(ui: &mut egui::Ui, label: &str, width: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 50.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label)
    });
    let ctx = ui.ctx();
    let hover = transition(ctx, response.id.with("hover"), response.hovered());
    let press = transition(
        ctx,
        response.id.with("press"),
        response.is_pointer_button_down_on(),
    );
    let body = rect.shrink(1.5 * press);
    let radius = CornerRadius::same(16);
    ui.painter()
        .add(shadow((40. + 45. * hover * (1. - press)) as u8, 18, 6).as_shape(body, radius));
    ui.painter().rect_filled(
        body,
        radius,
        mix(ACCENT, Color32::from_rgb(35, 108, 244), hover),
    );
    focus_ring(ui, &response, body, 16.);
    ui.painter().text(
        body.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::new(16., emphasis_family()),
        Color32::WHITE,
    );
    ui.painter().arrow(
        body.right_center() + Vec2::new(-34. + 4. * hover, 0.),
        Vec2::new(14., 0.),
        Stroke::new(1.8_f32, Color32::WHITE),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Full-width row with a sliding switch: the whole row can be clicked.
pub(super) fn toggle(ui: &mut egui::Ui, value: &mut bool, label: &str) -> egui::Response {
    let (rect, mut response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.), egui::Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Checkbox,
            response.enabled(),
            *value,
            label,
        )
    });
    let t = transition(ui.ctx(), response.id, *value);
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(14.5),
        INK,
    );
    let track = egui::Rect::from_center_size(
        rect.right_center() - Vec2::new(23., 0.),
        Vec2::new(40., 23.),
    );
    ui.painter()
        .rect_filled(track, 11.5, mix(TRACK_OFF, ACCENT, t));
    let knob = egui::pos2(
        egui::lerp(track.left() + 11.5..=track.right() - 11.5, t),
        track.center().y,
    );
    ui.painter().circle_filled(knob, 8.5, Color32::WHITE);
    focus_ring(ui, &response, track, 11.5);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Quality selector with a highlight that slides to the chosen value.
pub(super) fn quality_selector(ui: &mut egui::Ui, value: &mut Quality) {
    const ALL: [Quality; 3] = [Quality::Sharp, Quality::Balanced, Quality::Fluid];
    let (rect, base) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.), egui::Sense::hover());
    ui.painter().rect_filled(rect, 13., TRACK);
    let inner = rect.shrink(4.);
    let step = inner.width() / ALL.len() as f32;
    let segment = |i: f32| {
        egui::Rect::from_min_size(
            inner.min + Vec2::new(i * step, 0.),
            Vec2::new(step, inner.height()),
        )
    };
    let responses: Vec<_> = ALL
        .iter()
        .enumerate()
        .map(|(i, quality)| {
            let response = ui.interact(segment(i as f32), base.id.with(i), egui::Sense::click());
            if response.clicked() {
                *value = *quality;
            }
            response.on_hover_cursor(egui::CursorIcon::PointingHand)
        })
        .collect();
    let selected = ALL.iter().position(|q| q == value).unwrap_or(0);
    let time = ui.style().animation_time;
    let position = ui
        .ctx()
        .animate_value_with_time(base.id.with("pill"), selected as f32, time);
    let pill = segment(position);
    ui.painter()
        .add(shadow(36, 8, 2).as_shape(pill, CornerRadius::same(10)));
    ui.painter().rect_filled(pill, 10., Color32::WHITE);
    for (i, (quality, response)) in ALL.iter().zip(&responses).enumerate() {
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::RadioButton,
                response.enabled(),
                i == selected,
                quality.label(),
            )
        });
        let active = i == selected || response.hovered();
        let t = transition(ui.ctx(), response.id.with("text"), active);
        ui.painter().text(
            response.rect.center(),
            egui::Align2::CENTER_CENTER,
            quality.label(),
            egui::FontId::new(13.5, emphasis_family()),
            mix(MUTED, ACCENT, t),
        );
        focus_ring(ui, response, response.rect.shrink(3.), 8.);
    }
}

/// Borderless button that fades in a soft background on hover.
pub(super) fn quiet_button(ui: &mut egui::Ui, label: &str, color: Color32) -> egui::Response {
    let font = egui::FontId::new(13.5, emphasis_family());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, color);
    let size = Vec2::new((galley.size().x + 22.).max(34.), 34.);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label)
    });
    let t = transition(ui.ctx(), response.id, response.hovered());
    ui.painter()
        .rect_filled(rect, 12., color.gamma_multiply(0.05 + 0.09 * t));
    focus_ring(ui, &response, rect.shrink(3.), 9.);
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, color);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn visibility_button(ui: &mut egui::Ui, visible: bool) -> egui::Response {
    let label = if visible {
        "Nascondi password"
    } else {
        "Mostra password"
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(38., 46.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label)
    });
    let t = transition(ui.ctx(), response.id, response.hovered());
    let stroke = Stroke::new(1.6_f32, mix(MUTED, ACCENT, t));
    let c = rect.center();
    let lid = |sign: f32| {
        egui::Shape::line(
            (0..=12)
                .map(|i| {
                    let x = i as f32 / 6. - 1.;
                    c + Vec2::new(x * 10., sign * 6.5 * (1. - x * x))
                })
                .collect(),
            stroke,
        )
    };
    ui.painter().extend([lid(1.), lid(-1.)]);
    ui.painter().circle_stroke(c, 2.7, stroke);
    if visible {
        ui.painter()
            .line_segment([c + Vec2::new(-8., 8.), c + Vec2::new(8., -8.)], stroke);
    }
    focus_ring(ui, &response, rect.shrink(4.), 8.);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

/// Marks a saved password; a click forgets it.
pub(super) fn lock_button(
    ui: &mut egui::Ui,
    host: &str,
    enabled: bool,
    color: Color32,
) -> egui::Response {
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.), sense);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            enabled,
            format!("Dimentica la password di {host}"),
        )
    });
    let t = transition(ui.ctx(), response.id, enabled && response.hovered());
    ui.painter()
        .rect_filled(rect, 10., Color32::WHITE.gamma_multiply(t));
    paint_lock(ui.painter(), rect.center(), mix(color, ACCENT, t));
    focus_ring(ui, &response, rect.shrink(3.), 7.);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Password salvata · clic per dimenticarla")
}

pub(super) fn paint_monitor(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    let stroke = Stroke::new(1.6_f32, color);
    let screen = egui::Rect::from_center_size(center - Vec2::new(0., 2.), Vec2::new(18., 12.5));
    painter.rect_stroke(screen, 3.5, stroke, egui::StrokeKind::Middle);
    let foot = center + Vec2::new(0., 8.);
    painter.line_segment([screen.center_bottom(), foot], stroke);
    painter.line_segment([foot - Vec2::new(4., 0.), foot + Vec2::new(4., 0.)], stroke);
}

fn paint_lock(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    let body = egui::Rect::from_center_size(center + Vec2::new(0., 2.5), Vec2::new(10., 7.5));
    painter.rect_filled(body, 2., color);
    let arc = (0..=10)
        .map(|i| {
            let a = std::f32::consts::PI * (1. + i as f32 / 10.);
            center + Vec2::new(a.cos() * 3., a.sin() * 3.5 - 1.)
        })
        .collect();
    painter.add(egui::Shape::line(arc, Stroke::new(1.5_f32, color)));
}

pub(super) fn emphasis_family() -> egui::FontFamily {
    egui::FontFamily::Name("emphasis".into())
}

pub(super) fn emphasis(text: &str, size: f32) -> RichText {
    RichText::new(text)
        .family(emphasis_family())
        .size(size)
        .color(INK)
}
