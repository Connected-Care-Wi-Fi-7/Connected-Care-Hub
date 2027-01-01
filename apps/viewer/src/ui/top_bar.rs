//! Parts of the header: mode, connection, session clock and the View menu.

use bevy_egui::egui::{self, Align2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::{PanelVisibility, ViewMode, icons::Icon, widgets};
use crate::{
    bridge::{BridgeStats, ReplayStatus},
    scenario::{DOES_NOT_FIT, Scenarios},
    theme::{Theme, TypeStep},
};

pub(super) struct Status<'a> {
    pub(super) stats: &'a BridgeStats,
    pub(super) feed_name: &'a str,
    pub(super) session_ns: Option<u64>,
    pub(super) theme_message: Option<&'a str>,
}

pub(super) fn logo(p: &egui::Painter, theme: &Theme, rect: Rect) {
    let fill = theme.accent.selection.egui();
    p.rect_filled(rect, theme.size.radius * 1.25, fill);
    let ink = theme.text.on_accent.egui();
    Icon::Pulse.paint(p, rect.center(), rect.height() * 0.7, ink);
}

pub(super) fn mode_tabs(ui: &mut Ui, theme: &Theme, rect: Rect, mode: &mut ViewMode) {
    let mut engineer = *mode == ViewMode::Engineering;
    let labels = ["Care", "Engineering"];
    if widgets::segmented(ui, theme, rect, "mode", labels, &mut engineer) {
        *mode = if engineer {
            ViewMode::Engineering
        } else {
            ViewMode::Care
        };
    }
}

pub(super) fn feed_status(ui: &Ui, theme: &Theme, rect: Rect, status: &Status) -> bool {
    let p = ui.painter();
    let font = theme.strong(TypeStep::Meta);
    let gap = theme.space(1.5).clamp(8.0, 16.0);
    let y = rect.center().y;
    let mono = theme.mono();
    let elapsed = status
        .session_ns
        .map(widgets::clock)
        .unwrap_or_else(|| "--:--:--".into());
    let time = p.text(
        rect.right_center(),
        Align2::RIGHT_CENTER,
        elapsed,
        mono,
        theme.text.primary.egui(),
    );
    Icon::Clock.paint(
        p,
        pos2(time.left() - gap, y),
        theme.size.body + 2.0,
        theme.text.muted.egui(),
    );
    ui.interact(time, ui.id().with("timer"), Sense::hover())
        .on_hover_text("Elapsed session time");
    let line_x = time.left() - gap * 2.7;
    p.vline(
        line_x,
        y - theme.size.body * 0.6..=y + theme.size.body * 0.6,
        Stroke::new(1.0, theme.line.subtle.egui()),
    );
    let (name, colour) = match &status.stats.replay {
        ReplayStatus::Finished => ("Replay complete", theme.text.muted),
        ReplayStatus::Failed(_) => ("Replay failed", theme.status.warning),
        _ if status.stats.connected => (status.feed_name, theme.status.ok),
        _ => ("Disconnected", theme.status.warning),
    };
    let name_rect = p.text(
        pos2(line_x - gap, y),
        Align2::RIGHT_CENTER,
        name,
        font.clone(),
        colour.egui(),
    );
    if let ReplayStatus::Failed(reason) = &status.stats.replay {
        ui.interact(name_rect, ui.id().with("replay-failure"), Sense::hover())
            .on_hover_text(reason);
    }
    let dot = pos2(name_rect.left() - gap, y);
    p.circle_filled(dot, theme.size.body * 0.53, colour.egui_alpha(25));
    p.circle_filled(dot, theme.size.body * 0.26, colour.egui());
    if let Some(error) = status.theme_message {
        let bounds = Rect::from_min_max(
            pos2(rect.left(), y - theme.control() * 0.5),
            pos2(dot.x - gap * 1.75, y + theme.control() * 0.5),
        );
        let warning = ui
            .interact(bounds, ui.id().with("invalid-theme"), Sense::click())
            .on_hover_text(error)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        widgets::line(
            p,
            bounds,
            "Theme file invalid",
            font,
            theme.status.warning.egui(),
        );
        return warning.clicked();
    }
    false
}

pub(super) fn view_menu(
    ui: &Ui,
    theme: &Theme,
    rect: Rect,
    panels: &mut PanelVisibility,
    light: &mut bool,
    scenarios: Option<&mut Scenarios>,
) {
    let response = ui
        .interact(rect, ui.id().with("view"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let hover = widgets::feedback(ui, theme, &response, "View");
    let fill = theme.surface.panel.mix(theme.accent.tint, hover);
    let p = ui.painter();
    p.rect(
        rect,
        theme.radius(),
        fill.egui(),
        Stroke::new(1.0, theme.line.subtle.egui()),
        StrokeKind::Inside,
    );
    let has_text = rect.width() > rect.height();
    let body = theme.size.body;
    let centre = if has_text {
        rect.left_center() + vec2(body * 1.45, 0.0)
    } else {
        rect.center()
    };
    Icon::Panels.paint(p, centre, body + 4.0, theme.text.primary.egui());
    if has_text {
        p.text(
            centre + vec2(body * 1.2, 0.0),
            Align2::LEFT_CENTER,
            "View",
            theme.strong(TypeStep::Body),
            theme.text.primary.egui(),
        );
    }
    // Stay open for clicks inside, so the seed box can take focus and the
    // toggles can be flipped in turn. Entries that switch away close it.
    egui::Popup::menu(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .gap(theme.space(1.0))
        .show(|ui| {
            ui.set_min_width(theme.size.body * 15.5);
            ui.label(egui::RichText::new("Appearance").strong());
            ui.horizontal(|ui| {
                ui.radio_value(light, false, "Dark");
                ui.radio_value(light, true, "Light");
            });
            ui.separator();
            // The scenarios are taller than a small window.
            let window = ui.ctx().viewport_rect().bottom();
            let height = window - rect.bottom() - theme.size.body * 9.0;
            egui::ScrollArea::vertical()
                .max_height(height)
                // A pop-up otherwise offers less height than the window has.
                .min_scrolled_height(height)
                .show(ui, |ui| {
                    if let Some(scenarios) = scenarios {
                        scenario_menu(ui, scenarios);
                        ui.separator();
                    }
                    ui.checkbox(&mut panels.tuning, "Theme tuning (F12)");
                });
        });
    response.on_hover_text("Appearance and scenario");
}

/// Replace or restart the feed without restarting the viewer.
fn scenario_menu(ui: &mut Ui, scenarios: &mut Scenarios) {
    ui.label(egui::RichText::new("Scenario").strong());
    let current = scenarios.current;
    for scenario in scenarios.available() {
        let radio = egui::RadioButton::new(scenario == current, scenario.label());
        let response = ui
            .add_enabled(scenarios.fits(scenario), radio)
            .on_disabled_hover_text(DOES_NOT_FIT);
        if response.clicked() {
            scenarios.request(scenario);
            ui.close();
        }
    }
    let mut estimated = scenarios.estimated;
    ui.checkbox(&mut estimated, "Estimate positions")
        .on_hover_text(
            "Run example scenes through the DSP, mapping and alert stages. \
             Off replays the scripted positions.",
        );
    scenarios.set_estimated(estimated);
    if ui.button("Restart scenario").clicked() {
        scenarios.request(current);
        ui.close();
    }
    if scenarios.route_seed().is_some() {
        seed_controls(ui, scenarios);
    }
}

/// Show and change the route seed of a running example with a generated walk.
fn seed_controls(ui: &mut Ui, scenarios: &mut Scenarios) {
    ui.separator();
    let valid = scenarios.seed_text.trim().parse::<u64>().is_ok();
    ui.horizontal(|ui| {
        ui.label("Seed");
        let field = ui
            .add(
                egui::TextEdit::singleline(&mut scenarios.seed_text)
                    .desired_width(90.0)
                    .hint_text("0 or more"),
            )
            .on_hover_text("The route seed of this scene. Type another and press Enter.");
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let apply = ui
            .add_enabled(valid, egui::Button::new("Apply"))
            .on_disabled_hover_text("Type a whole number from 0 to 18446744073709551615");
        if entered || apply.clicked() {
            scenarios.apply_seed_text();
        }
    });
    if ui
        .button("New seed")
        .on_hover_text("Restart this scene with a new random walk")
        .clicked()
    {
        scenarios.new_seed();
    }
}
