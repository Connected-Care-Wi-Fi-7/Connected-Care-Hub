//! The dashboard layout, Room map (#113): the room in the centre, status tiles on the left
//! and alerts on the right, on dark blue. Nothing is drawn over the room, so a
//! possible fall never hides the person.

use bevy::prelude::ResMut;
use bevy_egui::egui::{self, Rect, Stroke, Ui, UiBuilder, pos2, vec2};

use super::{
    Controls, Feed, PanelVisibility, ViewMode, ViewState, draw_plan,
    room_alerts::{Context, RoomAlerts},
    room_tiles::{self, LastSeen, Status},
    top_bar, widgets,
};
use crate::{
    scenario::Scenarios,
    theme::{Theme, TypeStep},
};

/// What the dashboard remembers between frames.
#[derive(Default)]
pub(super) struct RoomMap {
    /// The user's own theme. The one on screen is made from it.
    base: Option<Theme>,
    /// On a small window, Engineering swaps the room for the details.
    details: bool,
    last: LastSeen,
    alerts: RoomAlerts,
}

impl RoomMap {
    /// Applies the colours and sizes to the user's theme. Writes the theme
    /// only when it changes.
    pub(super) fn sync(&mut self, window: egui::Vec2, light: bool, theme: &mut ResMut<Theme>) {
        // Larger text and panels on a large screen seen from afar.
        let scale = (window.x / 1280.0).min(window.y / 760.0);
        let wanted = self.base_mut(theme).dashboard(light, scale.clamp(1.0, 1.3));
        if wanted != **theme {
            **theme = wanted;
        }
    }

    /// The theme the tuning window edits and saves: always the user's own.
    /// `loaded` is the theme from the file, on the first call.
    pub(super) fn base_mut(&mut self, loaded: &Theme) -> &mut Theme {
        self.base.get_or_insert_with(|| loaded.clone())
    }

    /// Remembers where people are and when they move.
    pub(super) fn observe(&mut self, feed: &Feed, now: f64) {
        self.last.observe(feed, now);
    }
}

fn compact(width: f32, theme: &Theme) -> bool {
    width < theme.size.body * 64.0
}

/// Draws the dashboard and returns the pipeline IDs whose titles were visible.
pub(super) fn show(
    root: &mut Ui,
    feed: &Feed,
    view: &mut ViewState,
    controls: &mut Controls,
) -> Option<Vec<u64>> {
    let theme: &Theme = &view.theme;
    let now = feed.time.elapsed_secs_f64();
    let width = root.available_width();
    let status = top_bar::Status {
        stats: &feed.stats,
        feed_name: feed.name.0,
        session_ns: feed.session_ns(),
        theme_message: view.file.message.as_deref(),
    };
    header(
        root,
        theme,
        &status,
        &mut view.mode,
        &mut view.panels,
        &mut view.settings.light,
        view.scenarios.as_deref_mut(),
    );
    let mode = *view.mode;
    let gap = theme.space(1.5).clamp(8.0, 16.0).round();
    let bounds = root.available_rect_before_wrap().shrink(gap);
    if !bounds.is_positive() {
        return None;
    }
    let mut content = root.new_child(UiBuilder::new().max_rect(bounds));
    let ui = &mut content;
    ui.set_clip_rect(bounds);
    let small = compact(width, theme);
    let side = theme.size.right_panel_width.min(bounds.width() * 0.4);
    let right = bounds.with_min_x((bounds.right() - side).round());
    let mut centre = bounds.with_max_x(right.left() - gap);
    let engineering = mode == ViewMode::Engineering;
    controls.plan.simple = !engineering;
    // The tiles are the key to the zone colours, unless they are hidden.
    controls.plan.zone_names = if small {
        engineering
    } else {
        view.panels.expanded
    };
    let tiles = Status {
        theme,
        feed,
        log: &view.log,
        last: &controls.room.last,
        mode,
        now,
    };
    let mut show_room = true;
    if small {
        let h = if engineering {
            theme.control()
        } else {
            room_tiles::strip_height(theme)
        };
        let top = centre.with_max_y(centre.top() + h);
        centre.min.y = top.bottom() + gap;
        let mut ui = child(ui, top, "room-top");
        if engineering {
            let labels = ["Room", "Details"];
            let details = &mut controls.room.details;
            widgets::segmented(&mut ui, theme, top, "room-details", labels, details);
            show_room = !*details;
        } else {
            room_tiles::strip(&mut ui, &tiles);
        }
        if !show_room {
            let mut ui = child(&mut ui, centre, "room-left");
            ui.set_clip_rect(centre);
            let tiles = Status {
                last: &controls.room.last,
                ..tiles
            };
            room_tiles::column(&mut ui, &tiles, &mut controls.plan);
        }
    } else if !view.panels.expanded {
        let wanted = theme.size.left_panel_width * if engineering { 0.95 } else { 0.75 };
        let left = centre.with_max_x((centre.left() + wanted.max(200.0)).round());
        centre.min.x = left.right() + gap;
        room_tiles::column(
            &mut child(ui, left, "room-left"),
            &tiles,
            &mut controls.plan,
        );
    }
    if show_room {
        draw_plan(
            &mut child(ui, centre, "room-centre"),
            theme,
            feed,
            &view.log,
            &mut view.panels,
            mode,
            &mut controls.plan,
            view.room_view.as_deref_mut(),
        );
    } else if let Some(room) = view.room_view.as_deref_mut() {
        room.enabled = false;
    }
    let lost = !feed.stats.positions_available();
    let cx = Context {
        theme,
        mode,
        now,
        lost: lost.then(|| controls.room.last.last_seen(now)),
    };
    let alerts = &mut controls.room.alerts;
    Some(alerts.show(&mut child(ui, right, "room-right"), &cx, &mut view.log))
}

/// Logo, mode, feed state and the View menu. The alert count stays in the alert
/// column, which is always on screen, so there is no bell here.
fn header(
    root: &mut Ui,
    theme: &Theme,
    status: &top_bar::Status,
    mode: &mut ViewMode,
    panels: &mut PanelVisibility,
    light: &mut bool,
    scenarios: Option<&mut Scenarios>,
) {
    let width = root.available_width();
    let body = theme.size.body;
    let h = theme.control();
    let gap = theme.space(1.5).clamp(8.0, 16.0);
    egui::Panel::top("room-map-header")
        .exact_size((h + gap * 1.5).round())
        .resizable(false)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(theme.surface.panel.egui()))
        .show(root, |ui| {
            let r = ui.max_rect();
            let y = r.center().y;
            let at = |x: f32, w: f32| Rect::from_center_size(pos2(x + w * 0.5, y), vec2(w, h));
            let line = Stroke::new(1.0, theme.line.subtle.egui());
            ui.painter().hline(r.x_range(), r.bottom() - 0.5, line);
            let logo = at(r.left() + gap, h);
            top_bar::logo(ui.painter(), theme, logo);
            let mut x = logo.right() + gap;
            if width > body * 68.0 {
                let name = ui.painter().text(
                    pos2(x, y),
                    egui::Align2::LEFT_CENTER,
                    "Connected Care",
                    theme.strong(TypeStep::Panel),
                    theme.text.primary.egui(),
                );
                x = name.right() + gap * 2.0;
            }
            let tabs = at(x, body * 15.0);
            top_bar::mode_tabs(ui, theme, tabs, mode);
            let menu = if width < body * 52.0 { h } else { body * 6.1 };
            let menu = at(r.right() - gap - menu, menu);
            top_bar::view_menu(ui, theme, menu, panels, light, scenarios);
            let state = Rect::from_min_max(
                pos2(tabs.right() + gap, r.top()),
                pos2(menu.left() - gap, r.bottom()),
            );
            if top_bar::feed_status(ui, theme, state, status) {
                panels.tuning = true;
            }
        });
}

fn child(ui: &mut Ui, rect: Rect, name: &str) -> Ui {
    let mut child = ui.new_child(UiBuilder::new().id_salt(name).max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child
}
