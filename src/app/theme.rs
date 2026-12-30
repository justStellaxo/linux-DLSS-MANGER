use super::*;
use egui::{Align2, FontId, Rect, Stroke, StrokeKind, TextStyle, vec2};
const INK: Color32 = Color32::from_rgb(225, 232, 237);
const MUTED: Color32 = Color32::from_rgb(157, 171, 182);
const OUTLINE: Color32 = Color32::from_rgb(125, 140, 151);
pub fn setup(ctx: &egui::Context) {
    ctx.set_visuals(egui::Visuals::dark());
    ctx.global_style_mut(|s| {
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(15.));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(15.));
        s.text_styles
            .insert(TextStyle::Heading, FontId::proportional(21.));
        s.text_styles
            .insert(TextStyle::Monospace, FontId::monospace(14.));
        s.spacing.interact_size.y = 30.;
        s.spacing.button_padding = vec2(12., 7.);
        s.visuals.widgets.noninteractive.fg_stroke.color = INK;
        s.visuals.weak_text_color = Some(MUTED);
        s.visuals.hyperlink_color = GREEN;
        s.visuals.selection.bg_fill = Color32::from_rgb(47, 78, 62);
        s.visuals.selection.stroke = Stroke::new(1.5, GREEN);
        s.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(49, 60, 69);
        s.visuals.widgets.inactive.fg_stroke.color = INK;
        s.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(65, 84, 86);
        s.visuals.widgets.hovered.bg_stroke = Stroke::new(1., GREEN);
        s.visuals.widgets.inactive.corner_radius = 6.into();
        s.visuals.widgets.hovered.corner_radius = 6.into();
        s.visuals.extreme_bg_color = Color32::from_rgb(13, 17, 21);
    });
}
/// Boxes, circles and text fields are hardly visible without an outline.
pub fn outline(ui: &mut Ui) {
    ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1., OUTLINE);
}
pub fn checkbox(ui: &mut Ui, on: &mut bool, text: &str) -> egui::Response {
    ui.scope(|ui| {
        outline(ui);
        ui.checkbox(on, text)
    })
    .inner
}
pub fn text_field(ui: &mut Ui, field: egui::TextEdit) -> egui::Response {
    ui.scope(|ui| {
        outline(ui);
        ui.add(field)
    })
    .inner
}
fn glyph(ui: &Ui, at: egui::Pos2, kind: usize, color: Color32) {
    let paint = ui.painter();
    let line = Stroke::new(1.6, color);
    let r = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(at + vec2(x, y), vec2(w, h));
    let rect = |x, y, w, h| {
        paint.rect_stroke(r(x, y, w, h), 2, line, StrokeKind::Inside);
    };
    let segment = |x, y, u, v| {
        paint.line_segment([at + vec2(x, y), at + vec2(u, v)], line);
    };
    match kind {
        0 => {
            for y in [0., 11.] {
                for x in [0., 11.] {
                    rect(x, y, 8., 8.)
                }
            }
        }
        1 => {
            rect(0., 2., 19., 15.);
            segment(4., 9., 10., 9.);
            segment(7., 6., 7., 12.);
            paint.circle_filled(at + vec2(14., 9.), 1.6, color);
        }
        2 => {
            rect(0., 0., 19., 8.);
            rect(0., 11., 19., 8.);
            for y in [4., 15.] {
                segment(4., y, 8., y)
            }
        }
        3 => {
            for (x, y) in [(6., 2.), (13., 9.), (8., 16.)] {
                segment(0., y, 19., y);
                paint.circle_filled(at + vec2(x, y), 3., color);
            }
        }
        4 => {
            segment(1., 0., 1., 18.);
            segment(0., 18., 19., 18.);
            for (x, y) in [(5., 9.), (10., 3.), (15., 6.)] {
                paint.rect_filled(r(x, y, 3., 15. - y), 1, color);
            }
        }
        5 => {
            rect(0., 1., 19., 14.);
            segment(9., 14., 9., 18.);
            segment(4., 18., 15., 18.);
        }
        7 => {
            rect(1., 8., 17., 11.);
            segment(5., 8., 5., 2.);
            segment(5., 1., 13., 1.);
            segment(13., 2., 13., 5.);
            paint.circle_filled(at + vec2(9.5, 13.5), 1.8, color);
        }
        _ => {
            rect(1., 5., 17., 13.);
            rect(0., 0., 19., 6.);
            segment(7., 10., 12., 10.);
        }
    }
}
pub fn sidebar(ui: &mut Ui, page: &mut usize) {
    ui.add_space(10.);
    let (logo, _) = ui.allocate_exact_size(vec2(176., 42.), egui::Sense::hover());
    let p = ui.painter();
    for n in 0..3 {
        let d = n as f32 * 5.;
        let pos = logo.min + vec2(2. + d, 11. - d);
        let r = Rect::from_min_size(pos, vec2(27., 24.));
        p.rect_filled(r, 5, Color32::from_rgb(22, 26, 30));
        p.rect_stroke(
            r,
            5,
            Stroke::new(2., GREEN.gamma_multiply(0.5 + 0.25 * n as f32)),
            StrokeKind::Inside,
        );
    }
    p.text(
        logo.min + vec2(50., -3.),
        Align2::LEFT_TOP,
        "DLSS",
        FontId::proportional(24.),
        INK,
    );
    p.text(
        logo.min + vec2(51., 25.),
        Align2::LEFT_TOP,
        "MANAGER",
        FontId::monospace(12.),
        GREEN,
    );
    ui.add_space(28.);
    for i in ORDER {
        let name = &PAGES[i];
        if i == 5 {
            ui.add_space(12.);
            ui.separator();
            ui.add_space(12.);
        }
        let selected = i == *page;
        let (r, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 42.), egui::Sense::click());
        let color = if selected { Color32::BLACK } else { INK };
        if selected || response.hovered() || response.has_focus() {
            ui.painter().rect_filled(
                r,
                7,
                if selected {
                    GREEN
                } else {
                    Color32::from_rgb(46, 55, 61)
                },
            );
        }
        glyph(ui, r.left_center() + vec2(12., -9.), i, color);
        ui.painter().text(
            r.left_center() + vec2(45., 0.),
            Align2::LEFT_CENTER,
            *name,
            FontId::proportional(16.),
            color,
        );
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, *name));
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            *page = i
        }
    }
    ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
        ui.weak(format!("Linux    /    {}", env!("CARGO_PKG_VERSION")));
    });
}
