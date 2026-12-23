//! The Room map design (#113): the room in the centre, status tiles on the left
//! and alerts on the right, on dark blue. Nothing is drawn over the room, so a
//! possible fall never hides the person.

use bevy::prelude::ResMut;
use bevy_egui::egui::{self, Rect, Stroke, Ui, UiBuilder, pos2, vec2};

use super::{
    Controls, Design, Feed, PanelId, PanelVisibility, ViewMode, ViewState, draw_plan,
    plan::Plan,
    room_alerts::{Context, RoomAlerts},
    room_tiles::{self, LastSeen, Status},
    top_bar, widgets,
};
use crate::{
    scenario::Scenarios,
    theme::{Theme, TypeStep},
};

/// What the design remembers between frames.
pub(super) struct RoomMap {
    design: Design,
    /// The user's own theme, kept while the Room map colours are applied.
    base: Option<Theme>,
    /// The 2D or 3D choice of the design that is not shown. Room map starts
    /// in 3D and Current in 2D, and each keeps its own.
    other_three_d: bool,
    /// On a small window, Engineering swaps the room for the details.
    details: bool,
    last: LastSeen,
    alerts: RoomAlerts,
}

impl Default for RoomMap {
    fn default() -> Self {
        Self {
            design: Design::Current,
            base: None,
            other_three_d: true,
            details: false,
            last: LastSeen::default(),
            alerts: RoomAlerts::default(),
        }
    }
}

impl RoomMap {
    /// Applies the chosen design's colours and sizes, and puts the user's
    /// theme back on return. Writes the theme only when it changes.
    pub(super) fn sync(
        &mut self,
        design: Design,
        window: egui::Vec2,
        theme: &mut ResMut<Theme>,
        plan: &mut Plan,
    ) {
        if design != self.design {
            self.design = design;
            std::mem::swap(&mut plan.three_d, &mut self.other_three_d);
            plan.whole_room = design == Design::RoomMap;
            // The room has a different shape on screen, so fit it again.
            plan.orbit = None;
        }
        let wanted = match design {
            Design::Current => {
                plan.simple = false;
                self.base.take()
            }
            Design::RoomMap => {
                let base = self.base.get_or_insert_with(|| (**theme).clone());
                // Larger text and panels on a large screen seen from afar.
                let scale = (window.x / 1280.0).min(window.y / 760.0);
                Some(base.room_map(scale.clamp(1.0, 1.3)))
            }
        };
        if let Some(wanted) = wanted
            && wanted != **theme
        {
            **theme = wanted;
        }
    }

    /// The theme the tuning window edits and saves: always the user's own.
    pub(super) fn base_mut(&mut self) -> Option<&mut Theme> {
        self.base.as_mut()
    }

    /// Keeps track of the person in every design, so switching loses nothing.
    pub(super) fn observe(&mut self, feed: &Feed, now: f64) {
        self.last.observe(feed, now);
    }
}

fn compact(width: f32, theme: &Theme) -> bool {
    width < theme.size.body * 64.0
}
