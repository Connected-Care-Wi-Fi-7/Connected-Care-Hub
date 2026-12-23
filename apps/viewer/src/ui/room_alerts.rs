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
