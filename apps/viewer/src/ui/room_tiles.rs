//! The left column of the Room map design (#113): one status tile per question
//! a caregiver has. Engineering adds tracks, radios and telemetry below.

use bevy_egui::egui::{self, Rect, Sense, Stroke, StrokeKind, Ui, vec2};

use super::{
    Feed, ViewMode,
    icons::Icon,
    info_panel, places,
    plan::{Plan, Selection},
    telemetry, widgets,
};
use crate::{
    alert_log::AlertLog,
    bridge::ReplayStatus,
    theme::{Theme, TypeStep},
};

/// Smaller shifts are measurement noise, not movement, in metres.
const MOVED: f64 = 0.15;

/// Where a person was last seen and last moved, kept after the feed is lost.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    point: [f64; 2],
    place: Option<String>,
    seen_at: f64,
    moved_at: f64,
}

/// Remembers the last person seen in this session.
#[derive(Default)]
pub(super) struct LastSeen(Option<Seen>);

impl LastSeen {
    /// Reads the newest positions. Call once per frame.
    pub(super) fn observe(&mut self, feed: &Feed, now: f64) {
        if feed.occupancy.0.is_none() {
            // A new session has started.
            self.0 = None;
        }
        // With several people, any of them moving counts as movement, but
        // compare a person with themselves: follow the lowest track ID.
        let Some(point) = people(feed).into_iter().next() else {
            return;
        };
        let place = feed.overlay.zone_at(point).map(str::to_owned);
        let still = self.0.as_ref().filter(|seen| {
            let [dx, dy] = [point[0] - seen.point[0], point[1] - seen.point[1]];
            dx.hypot(dy) < MOVED
        });
        self.0 = Some(match still {
            Some(seen) => Seen {
                place,
                seen_at: now,
                ..seen.clone()
            },
            None => Seen {
                point,
                place,
                seen_at: now,
                moved_at: now,
            },
        });
    }

    /// The line on the card that says monitoring has stopped.
    pub(super) fn last_seen(&self, now: f64) -> String {
        let Some(seen) = &self.0 else {
            return "Nobody seen in this session.".into();
        };
        let when = places::ago(now - seen.seen_at);
        match &seen.place {
            Some(place) => format!("Last seen: {place}, {when}"),
            None => format!("Last seen {when}"),
        }
    }
}

/// Current floor positions in project metres, one per person.
fn people(feed: &Feed) -> Vec<[f64; 2]> {
    let available = feed.stats.positions_available();
    let tracks = feed.trails.active.values().map(|trail| trail.latest);
    let mut points: Vec<_> = tracks.filter(|_| available).collect();
    for centre in feed.room.centroids(&feed.occupancy, available) {
        // A source may send a centroid and a track for the same person.
        if !points.contains(&centre) {
            points.push(centre);
        }
    }
    (points.into_iter())
        .map(|point| feed.room.project_position(point))
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Normal,
    Quiet,
    Active,
    Alarm,
}

struct Tile {
    icon: Icon,
    name: String,
    value: String,
    tone: Tone,
}

fn tiles(feed: &Feed, log: &AlertLog, last: &LastSeen, now: f64) -> Vec<Tile> {
    let people = people(feed);
    let live = feed.stats.positions_available() && feed.occupancy.0.is_some();
    // The estimate also loses a person who keeps still, so no position is
    // not proof of an empty room.
    let unsure = !live || (people.is_empty() && feed.pipeline.estimated());
    let count = match people.len() {
        _ if !feed.stats.positions_available() => "Unknown".into(),
        _ if !live => "Waiting for data".into(),
        0 if unsure => "No position now".into(),
        0 => "Nobody".into(),
        1 => "1 person".to_owned(),
        n => format!("{n} people"),
    };
    let mut tiles = vec![Tile {
        icon: Icon::Person,
        name: if feed.stats.replay == ReplayStatus::Finished {
            "In the room at the end".into()
        } else {
            "In the room".into()
        },
        value: count,
        tone: if unsure { Tone::Quiet } else { Tone::Normal },
    }];
    for (name, min, max) in &feed.overlay.zones {
        let inside = (people.iter())
            .any(|[x, y]| *x >= min[0] && *x < max[0] && *y >= min[1] && *y < max[1]);
        let fall = (log.ordered().take(log.unacknowledged_high()))
            .any(|alarm| alarm.place.as_deref() == Some(name));
        let (value, tone) = if fall {
            ("Possible fall", Tone::Alarm)
        } else if unsure {
            ("Unknown", Tone::Quiet)
        } else if inside {
            ("Occupied", Tone::Active)
        } else {
            ("Empty", Tone::Normal)
        };
        tiles.push(Tile {
            icon: if fall { Icon::Warning } else { Icon::Zone },
            name: name.clone(),
            value: value.into(),
            tone,
        });
    }
    tiles.push(Tile {
        icon: Icon::Clock,
        name: "Last movement".into(),
        value: match &last.0 {
            Some(seen) => places::ago(now - seen.moved_at),
            None => "None yet".into(),
        },
        tone: if live { Tone::Normal } else { Tone::Quiet },
    });
    tiles
}

fn tile(ui: &Ui, theme: &Theme, rect: Rect, tile: &Tile) {
    let p = ui.painter();
    let (fill, edge) = match tile.tone {
        Tone::Alarm => (theme.alarm.high_soft, theme.alarm.high),
        Tone::Active => (theme.accent.tint, theme.accent.selection),
        _ => (theme.surface.panel, theme.line.subtle),
    };
    p.rect(
        rect,
        theme.radius(),
        fill.egui(),
        Stroke::new(1.0, edge.egui()),
        StrokeKind::Inside,
    );
    let (disc, ink) = match tile.tone {
        Tone::Alarm => (theme.alarm.high, theme.text.on_accent),
        Tone::Active => (theme.accent.selection, theme.text.on_accent),
        Tone::Normal => (theme.accent.tint, theme.accent.selection),
        Tone::Quiet => (theme.surface.raised, theme.text.muted),
    };
    let body = theme.size.body;
    let inner = rect.shrink2(vec2(theme.space(1.5), theme.space(0.75)));
    let radius = (inner.height() * 0.5).min(body * 1.4);
    let centre = inner.left_center() + vec2(radius, 0.0);
    p.circle_filled(centre, radius, disc.egui());
    tile.icon.paint(p, centre, radius * 1.2, ink.egui());
    let text = inner.with_min_x(centre.x + radius + theme.space(1.25));
    let middle = text.center().y;
    let muted = theme.text.muted.egui();
    let name = text.with_max_y(middle).with_min_y(middle - body * 1.5);
    widgets::line(p, name, &tile.name, theme.font(TypeStep::Meta), muted);
    let ink = match tile.tone {
        Tone::Alarm => theme.alarm.high,
        Tone::Quiet => theme.text.muted,
        _ => theme.text.primary,
    };
    let value = text.with_min_y(middle).with_max_y(middle + body * 1.6);
    let font = theme.strong(TypeStep::Section);
    widgets::line(p, value, &tile.value, font, ink.egui());
}

/// Everything the tiles and the Engineering details read.
pub(super) struct Status<'a, 'w> {
    pub(super) theme: &'a Theme,
    pub(super) feed: &'a Feed<'w>,
    pub(super) log: &'a AlertLog,
    pub(super) last: &'a LastSeen,
    pub(super) mode: ViewMode,
    pub(super) now: f64,
}

/// The full column, scrolling if the window is too short.
pub(super) fn column(ui: &mut Ui, cx: &Status, plan: &mut Plan) {
    let theme = cx.theme;
    ui.spacing_mut().item_spacing.y = theme.space(1.25);
    egui::ScrollArea::vertical()
        .id_salt("room-tiles")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let size = vec2(ui.available_width(), theme.size.body * 4.6);
            for item in tiles(cx.feed, cx.log, cx.last, cx.now) {
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                tile(ui, theme, rect, &item);
            }
            if cx.mode == ViewMode::Engineering {
                details(ui, cx, plan);
            }
        });
}

/// One row of tiles above the room, for small windows.
pub(super) fn strip(ui: &mut Ui, cx: &Status) {
    let theme = cx.theme;
    ui.spacing_mut().item_spacing.x = theme.space(1.0);
    egui::ScrollArea::horizontal()
        .id_salt("room-strip")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut tiles = tiles(cx.feed, cx.log, cx.last, cx.now);
            // Only two or three fit, so a place with a fall comes first.
            tiles.sort_by_key(|tile| tile.tone != Tone::Alarm);
            ui.horizontal(|ui| {
                for item in tiles {
                    let alarm = item.tone == Tone::Alarm;
                    let width = theme.size.body * if alarm { 13.0 } else { 11.0 };
                    let size = vec2(width, strip_height(theme));
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    tile(ui, theme, rect, &item);
                }
            });
        });
}

pub(super) fn strip_height(theme: &Theme) -> f32 {
    theme.size.body * 3.8
}

/// Coordinates, radios and timing, which Care leaves out.
fn details(ui: &mut Ui, cx: &Status, plan: &mut Plan) {
    let (theme, feed) = (cx.theme, cx.feed);
    widgets::panel_frame(theme).show(ui, |ui| {
        ui.set_width(ui.available_width());
        info_panel::heading(ui, theme, "Tracks");
        if feed.trails.active.is_empty() {
            ui.label(widgets::muted(theme, "No active tracks"));
        }
        let at = |point| feed.room.project_position(point);
        for (&id, trail) in &feed.trails.active {
            let name = format!("Track {id}");
            info_panel::item(
                ui,
                theme,
                plan,
                Selection::Track(id),
                &name,
                at(trail.latest),
            );
        }
        info_panel::heading(ui, theme, "Radios");
        let devices = feed.devices();
        for (index, (name, point)) in devices.access_points.iter().enumerate() {
            let selection = Selection::AccessPoint(index);
            info_panel::item(ui, theme, plan, selection, name, at(*point));
        }
        for (index, (name, point)) in devices.receivers.iter().enumerate() {
            let selection = Selection::Receiver(index);
            info_panel::item(ui, theme, plan, selection, name, at(*point));
        }
        if feed.pipeline.estimated() {
            info_panel::estimate(ui, theme, feed);
        }
    });
    let size = vec2(ui.available_width(), telemetry::height(theme));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    super::panel_at(ui, theme, rect, "telemetry", |ui| {
        telemetry::show(ui, theme, feed, cx.log);
    });
}
