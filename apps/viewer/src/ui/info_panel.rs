//! Rows of the Engineering details, linked to the same tracks and devices as
//! the plan.

use bevy_egui::egui::{self, Align2, Sense, Stroke, Ui, vec2};

use super::{
    Feed,
    icons::Icon,
    plan::{Plan, Selection},
    widgets,
};
use crate::theme::{Theme, TypeStep, track_colour};

/// How far the real-stage estimate is from the scripted occupant.
pub(super) fn estimate(ui: &mut Ui, theme: &Theme, feed: &Feed) {
    section(ui, theme, "Estimate");
    let body = theme.size.body;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), body * 1.55), Sense::hover());
    let error = (feed.pipeline.position_error_m)
        .map_or_else(|| "—".to_owned(), |metres| format!("{metres:.2} m"));
    let value = ui.painter().text(
        r.right_center(),
        Align2::RIGHT_CENTER,
        error,
        theme.mono(),
        theme.text.primary.egui(),
    );
    widgets::line(
        ui.painter(),
        r.with_max_x(value.left() - theme.space(1.0)),
        "Position error",
        theme.font(TypeStep::Body),
        theme.text.muted.egui(),
    );
    ui.label(widgets::muted(theme, "Simulator-verified, scripted height"));
}

/// A section title without the separator above it.
pub(super) fn heading(ui: &mut Ui, theme: &Theme, label: &str) {
    ui.label(
        egui::RichText::new(label)
            .font(theme.strong(TypeStep::Body))
            .color(theme.text.primary.egui()),
    );
}

fn section(ui: &mut Ui, theme: &Theme, label: &str) {
    ui.add_space(theme.space(0.85));
    ui.separator();
    ui.add_space(theme.space(0.5));
    heading(ui, theme, label);
}

pub(super) fn item(
    ui: &mut Ui,
    theme: &Theme,
    plan: &mut Plan,
    selection: Selection,
    name: &str,
    position: [f64; 2],
) {
    let body = theme.size.body;
    let (r, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), theme.control() + theme.space(0.5)),
        Sense::hover(),
    );
    let selected = plan.selection == Some(selection);
    let response = ui
        .interact(r, ui.id().with(selection), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let hover = widgets::feedback(ui, theme, &response, name);
    let p = ui.painter();
    let fill = if selected {
        theme.accent.tint
    } else {
        theme.surface.panel.mix(theme.surface.raised, hover)
    };
    if selected || hover > 0.0 {
        p.rect_filled(r, theme.radius(), fill.egui());
    }
    let c = r.left_center() + vec2(body, 0.0);
    match selection {
        Selection::Track(id) => {
            p.circle_filled(c, body * 0.4, track_colour(id).egui());
            p.circle_stroke(c, body * 0.42, Stroke::new(1.5, theme.text.primary.egui()));
        }
        Selection::AccessPoint(_) => {
            Icon::Signal.paint(p, c, body * 1.45, theme.marker.access_point.egui())
        }
        Selection::Receiver(_) => {
            Icon::Receiver.paint(p, c, body * 1.45, theme.marker.receiver.egui())
        }
    }
    let [x, y] = position;
    let coords = format!("{x:.1}, {y:.1} m");
    let ink = if selected || response.hovered() {
        theme.accent.selection
    } else {
        theme.text.primary
    };
    let label = r.with_min_x(c.x + body * 1.3);
    let end = if r.width() >= body * 12.0 {
        let g = p.layout_no_wrap(coords.clone(), theme.mono(), theme.text.muted.egui());
        if g.size().x < label.width() * 0.6 {
            let start =
                label.right_center() - vec2(g.size().x + theme.space(0.5), g.size().y * 0.5);
            p.galley(start, g, theme.text.muted.egui());
            start.x - theme.space(0.5)
        } else {
            label.right()
        }
    } else {
        label.right()
    };
    widgets::line(
        p,
        label.with_max_x(end),
        name,
        theme.strong(TypeStep::Body),
        ink.egui(),
    );
    if response.clicked() {
        plan.select(selection);
    }
    response.on_hover_text(format!(
        "{name} · {coords}\nClick to focus or return to the room."
    ));
}
