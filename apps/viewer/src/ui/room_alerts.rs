//! The right column of the Room map design (#113): the newest possible fall as
//! a card, then every other alert as one row. Like the alert rail, it reports
//! the pipeline IDs whose titles it really drew.

use bevy_egui::egui::{self, Align2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

use super::{
    ViewMode,
    icons::Icon,
    places, telemetry,
    widgets::{self, ButtonKind},
};
use crate::{
    alarms::{Alarm, AlarmId, Condition, Priority, flash_on},
    alert_log::AlertLog,
    theme::{Theme, TypeStep},
};

enum Action {
    Later(AlarmId),
    Acknowledge(AlarmId),
    AcknowledgeRoutine,
}

enum Row<'a> {
    Alert(&'a Alarm),
    /// The heading above acknowledged alerts.
    Earlier,
}

/// Scroll state of the list.
#[derive(Default)]
pub(super) struct RoomAlerts {
    raised: u64,
}

/// What the column needs to know besides the alerts themselves.
pub(super) struct Context<'a> {
    pub(super) theme: &'a Theme,
    pub(super) mode: ViewMode,
    pub(super) now: f64,
    /// Set while the feed is lost: where and when a person was last seen.
    pub(super) lost: Option<String>,
}

/// Care shows only what a caregiver can act on, so not the viewer's own
/// timing conditions. Engineering shows every entry.
fn relevant(alarm: &Alarm, mode: ViewMode) -> bool {
    mode == ViewMode::Engineering
        || !matches!(
            alarm.condition(),
            Some(Condition::OverTarget | Condition::UpdatesDropped)
        )
}

impl RoomAlerts {
    /// Returns the pipeline IDs whose titles were visible on this pass.
    pub(super) fn show(&mut self, ui: &mut Ui, cx: &Context, log: &mut AlertLog) -> Vec<u64> {
        let theme = cx.theme;
        let mut area = ui.max_rect();
        let gap = theme.space(1.5).clamp(8.0, 16.0);
        let mut drawn = Vec::new();
        let mut action = None;
        let mut below = |height: f32| {
            let card = area.with_max_y((area.top() + height).min(area.bottom()));
            area.min.y = card.bottom() + gap;
            card
        };
        let fall = log.popup();
        if let Some(alarm) = fall {
            let rect = below(fall_height(theme));
            action = fall_card(ui, cx, rect, alarm, &mut drawn);
        }
        if let Some(seen) = &cx.lost {
            lost_card(ui, theme, below(lost_height(theme)), seen);
        }
        let hero = fall.map(Alarm::id);
        let shown: Vec<_> = log.ordered().filter(|a| relevant(a, cx.mode)).collect();
        let open = shown.iter().filter(|a| !a.acknowledged).count();
        let mut rows = Vec::with_capacity(shown.len() + 1);
        for (index, alarm) in shown.iter().enumerate() {
            if index == open {
                rows.push(Row::Earlier);
            }
            if Some(alarm.id()) != hero {
                rows.push(Row::Alert(alarm));
            }
        }
        // Bring a new alert into view, unless someone is using the list.
        let busy = ui.rect_contains_pointer(area);
        let jump = log.raised() != self.raised && !busy;
        if !busy {
            self.raised = log.raised();
        }
        let routine = log.has_unacknowledged_routine();
        if let Some(chosen) = list(ui, cx, area, (open, routine), &rows, jump, &mut drawn) {
            action = Some(chosen);
        }
        match action {
            Some(Action::Later(id)) => log.dismiss_popup(id),
            Some(Action::Acknowledge(id)) => {
                log.acknowledge(id);
            }
            Some(Action::AcknowledgeRoutine) => log.acknowledge_routine(),
            None => {}
        }
        drawn
    }
}

fn fall_height(theme: &Theme) -> f32 {
    theme.size.body * 4.6 + theme.control() + theme.inset() * 2.0
}

fn lost_height(theme: &Theme) -> f32 {
    theme.size.body * 4.6 + theme.inset() * 1.5
}

/// The newest possible fall that nobody has acknowledged or put aside.
fn fall_card(
    ui: &mut Ui,
    cx: &Context,
    rect: Rect,
    alarm: &Alarm,
    drawn: &mut Vec<u64>,
) -> Option<Action> {
    let theme = cx.theme;
    let mut ui = ui.new_child(UiBuilder::new().id_salt(alarm.id()).max_rect(rect));
    ui.shrink_clip_rect(rect);
    let steady = theme.behaviour.reduced_motion;
    let on = steady || flash_on(cx.now, theme.behaviour.flash_hz);
    let edge = if on {
        theme.alarm.high
    } else {
        theme.alarm.high_line
    };
    let p = ui.painter();
    p.rect(
        rect,
        theme.radius(),
        theme.alarm.high_soft.egui(),
        Stroke::new(2.0, edge.egui()),
        StrokeKind::Inside,
    );
    let body = theme.size.body;
    let inner = rect.shrink(theme.inset());
    let icon = Rect::from_min_size(inner.min, vec2(body * 3.0, body * 3.0));
    p.circle_filled(icon.center(), body * 1.5, theme.alarm.high.egui());
    let ink = theme.text.on_accent.egui();
    Icon::Warning.paint(p, icon.center(), body * 1.8, ink);
    let text = inner.with_min_x(icon.right() + theme.space(1.5));
    let title = text.with_max_y(text.top() + body * 1.8);
    widgets::line(
        p,
        title,
        alarm.title(),
        theme.strong(TypeStep::Panel),
        theme.text.primary.egui(),
    );
    if ui.clip_rect().contains_rect(title)
        && let Some(id) = alarm.pipeline_id()
    {
        drawn.push(id);
    }
    widgets::line(
        p,
        title.translate(vec2(0.0, body * 1.7)),
        &subtitle(cx, alarm),
        theme.strong(TypeStep::Body),
        theme.alarm.high.egui(),
    );
    let gap = theme.space(1.0);
    let buttons = inner.with_min_y(inner.bottom() - theme.control());
    // On a narrow column, shorten one label and give the other more room.
    let narrow = buttons.width() < theme.size.body * 17.0;
    let (label, share) = if narrow {
        ("Dismiss", 0.42)
    } else {
        ("Dismiss for now", 0.5)
    };
    let split = buttons.left() + (buttons.width() - gap) * share;
    let left = buttons.with_max_x(split);
    let right = buttons.with_min_x(split + gap);
    ui.spacing_mut().button_padding.x = theme.space(0.5);
    let mut action = None;
    let later = widgets::button(theme, label, ButtonKind::DangerOutline);
    let later = ui
        .put(left, later)
        .on_hover_text("Moves this alert into the list. It stays open.");
    if later.clicked() {
        action = Some(Action::Later(alarm.id()));
    }
    let seen = widgets::button(theme, "Acknowledge", ButtonKind::Danger);
    if (ui.put(right, seen))
        .on_hover_text("Marks this alert as seen.")
        .clicked()
    {
        action = Some(Action::Acknowledge(alarm.id()));
    }
    action
}

/// Shown while no positions arrive, so an empty room is not read as safe.
fn lost_card(ui: &Ui, theme: &Theme, rect: Rect, seen: &str) {
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let warning = theme.status.warning;
    p.rect(
        rect,
        theme.radius(),
        theme.surface.panel.mix(warning, 0.14).egui(),
        Stroke::new(1.5, warning.egui()),
        StrokeKind::Inside,
    );
    let body = theme.size.body;
    let inner = rect.shrink2(vec2(theme.inset(), theme.inset() * 0.75));
    Icon::Warning.paint(
        &p,
        inner.left_top() + vec2(body, body * 0.8),
        body * 1.6,
        warning.egui(),
    );
    let title = Rect::from_min_max(
        inner.min + vec2(body * 2.6, 0.0),
        pos2(inner.right(), inner.top() + body * 1.6),
    );
    let lines = [
        ("Not monitoring", TypeStep::Section, warning),
        (
            "The sensor feed stopped.",
            TypeStep::Meta,
            theme.text.primary,
        ),
        (seen, TypeStep::Meta, theme.text.primary),
    ];
    for (index, (text, step, ink)) in lines.into_iter().enumerate() {
        let font = if index == 0 {
            theme.strong(step)
        } else {
            theme.font(step)
        };
        let row = title.translate(vec2(0.0, body * 1.55 * index as f32));
        widgets::line(&p, row, text, font, ink.egui());
    }
}

/// Place and age. Engineering also gets the measured latency.
fn subtitle(cx: &Context, alarm: &Alarm) -> String {
    let text = places::where_and_when(alarm, cx.now);
    if cx.mode == ViewMode::Engineering && alarm.latency.is_some() {
        format!("{text} · {}", telemetry::millis(alarm.latency))
    } else {
        text
    }
}
