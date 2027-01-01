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
    theme::{Rgb, Theme, TypeStep},
};

/// Smaller shifts are measurement noise, not movement, in metres.
const MOVED: f64 = 0.15;

/// How long the place of someone who is no longer detected is kept, in
/// seconds. If they are found there again, that is not a movement.
const REMEMBERED: f64 = 600.0;

/// The point a person has stayed close to since they last moved.
#[derive(Clone, Debug, PartialEq)]
struct Anchor {
    /// The track, when the source gives one.
    id: Option<u64>,
    point: [f64; 2],
    seen_at: f64,
}

/// Where people were last seen and when any of them last moved, kept after
/// the feed is lost.
#[derive(Default)]
pub(super) struct LastSeen {
    anchors: Vec<Anchor>,
    place: Option<String>,
    seen_at: Option<f64>,
    moved_at: Option<f64>,
}

impl LastSeen {
    /// Reads the newest positions. Call once per frame.
    pub(super) fn observe(&mut self, feed: &Feed, now: f64) {
        // A new session has started. A failed replay also clears the
        // occupancy, but that is when the last place matters most.
        let failed = matches!(feed.stats.replay, ReplayStatus::Failed(_));
        if feed.occupancy.0.is_none() && !failed {
            *self = Self::default();
        }
        let people = people(feed);
        if people.is_empty() {
            return;
        }
        self.see(&people, now);
        // With people in different places there is no single place to name.
        let mut places = people.iter().map(|(_, point)| feed.overlay.zone_at(*point));
        let first = places.next().flatten();
        self.place = (first.filter(|_| places.all(|place| place == first))).map(str::to_owned);
    }

    /// Compares each person with their own last position, so anyone moving
    /// counts, and one person is never compared with another.
    fn see(&mut self, people: &[(Option<u64>, [f64; 2])], now: f64) {
        self.seen_at = Some(now);
        let live: Vec<_> = people
            .iter()
            .map(|(id, _)| *id)
            .filter(Option::is_some)
            .collect();
        for &(id, point) in people {
            let near = |anchor: &Anchor| {
                let [dx, dy] = [point[0] - anchor.point[0], point[1] - anchor.point[1]];
                dx.hypot(dy) < MOVED
            };
            let own = (self.anchors.iter()).position(|anchor| id.is_some() && anchor.id == id);
            // Without a known track, someone at the same spot is the same
            // person, unless that spot belongs to a track seen right now.
            let free = |anchor: &Anchor| anchor.id.is_none_or(|other| !live.contains(&Some(other)));
            let known = own.or_else(|| (self.anchors.iter()).position(|a| near(a) && free(a)));
            match known.map(|index| &mut self.anchors[index]) {
                Some(anchor) if near(anchor) => {
                    anchor.id = id;
                    anchor.seen_at = now;
                }
                Some(anchor) => {
                    *anchor = Anchor {
                        id,
                        point,
                        seen_at: now,
                    };
                    self.moved_at = Some(now);
                }
                None => {
                    self.anchors.push(Anchor {
                        id,
                        point,
                        seen_at: now,
                    });
                    self.moved_at = Some(now);
                }
            }
        }
        // A person without a track leaves an old anchor behind as they walk.
        self.anchors
            .retain(|anchor| now - anchor.seen_at < REMEMBERED);
    }

    /// The line on the card that says monitoring has stopped.
    pub(super) fn last_seen(&self, now: f64) -> String {
        let Some(seen_at) = self.seen_at else {
            return "Nobody seen in this session.".into();
        };
        let when = places::ago(now - seen_at);
        match &self.place {
            Some(place) => format!("Last seen: {place}, {when}"),
            None => format!("Last seen {when}"),
        }
    }
}

/// Current floor positions in project metres, one per person, with their
/// track ID when the source gives one.
fn people(feed: &Feed) -> Vec<(Option<u64>, [f64; 2])> {
    let available = feed.stats.positions_available();
    let tracks = (feed.trails.active.iter()).map(|(&id, trail)| (Some(id), trail.latest));
    let mut points: Vec<_> = tracks.filter(|_| available).collect();
    for centre in feed.room.centroids(&feed.occupancy, available) {
        // A source may send a centroid and a track for the same person.
        if !points.iter().any(|(_, point)| *point == centre) {
            points.push((None, centre));
        }
    }
    (points.into_iter())
        .map(|(id, point)| (id, feed.room.project_position(point)))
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
    /// The colour of the zone on the map, which makes the tiles its key.
    zone: Option<Rgb>,
    name: String,
    value: String,
    tone: Tone,
}

fn tiles(theme: &Theme, feed: &Feed, log: &AlertLog, last: &LastSeen, now: f64) -> Vec<Tile> {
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
        zone: None,
        name: if feed.stats.replay == ReplayStatus::Finished {
            "In the room at the end".into()
        } else {
            "In the room".into()
        },
        value: count,
        tone: if unsure { Tone::Quiet } else { Tone::Normal },
    }];
    for (index, (name, min, max)) in feed.overlay.zones.iter().enumerate() {
        let inside = (people.iter())
            .any(|(_, [x, y])| *x >= min[0] && *x < max[0] && *y >= min[1] && *y < max[1]);
        let fall = (log.ordered().take(log.unacknowledged_high()))
            .any(|alarm| alarm.place.as_deref() == Some(name));
        let (here, tone) = if unsure {
            ("Unknown", Tone::Quiet)
        } else if inside {
            ("Occupied", Tone::Active)
        } else {
            ("Empty", Tone::Normal)
        };
        // A fall does not hide whether someone is there now.
        let (name, value, tone) = if fall {
            (format!("{name} · {here}"), "Possible fall", Tone::Alarm)
        } else {
            (name.clone(), here, tone)
        };
        tiles.push(Tile {
            icon: if fall { Icon::Warning } else { Icon::Zone },
            zone: Some(theme.zone_colour(index)),
            name,
            value: value.into(),
            tone,
        });
    }
    tiles.push(Tile {
        icon: Icon::Clock,
        zone: None,
        name: "Last movement".into(),
        value: match last.moved_at {
            Some(moved_at) => places::sentence(places::ago(now - moved_at)),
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
    let mut name = text.with_max_y(middle).with_min_y(middle - body * 1.5);
    if let Some(colour) = tile.zone {
        let size = vec2(body * 0.8, body * 0.8);
        let key = Rect::from_center_size(name.left_center() + vec2(size.x * 0.5, 0.0), size);
        p.rect_filled(key, 3.0, colour.egui());
        name.min.x = key.right() + theme.space(0.75);
    }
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
            for item in tiles(theme, cx.feed, cx.log, cx.last, cx.now) {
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
            let mut tiles = tiles(theme, cx.feed, cx.log, cx.last, cx.now);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anyone_moving_counts_as_the_last_movement() {
        let mut last = LastSeen::default();
        let two = |x: f64| [(Some(1), [1.0, 1.0]), (Some(2), [x, 3.0])];
        last.see(&two(3.0), 0.0);
        assert_eq!(last.moved_at, Some(0.0));
        last.see(&two(3.05), 5.0);
        assert_eq!(last.moved_at, Some(0.0), "noise is not movement");
        // The person with the higher track ID walks while the other keeps still.
        last.see(&two(3.5), 10.0);
        assert_eq!(last.moved_at, Some(10.0));
        // One track ends. The person who stays did not move.
        last.see(&two(3.5)[..1], 20.0);
        assert_eq!(last.moved_at, Some(10.0));
        // Found again at the same spot under a new track ID.
        last.see(&[(Some(1), [1.0, 1.0]), (Some(7), [3.5, 3.0])], 30.0);
        assert_eq!(last.moved_at, Some(10.0));
    }

    #[test]
    fn people_without_tracks_are_matched_by_position() {
        let mut last = LastSeen::default();
        last.see(&[(None, [1.0, 1.0]), (None, [3.0, 3.0])], 0.0);
        last.see(&[(None, [3.0, 3.0]), (None, [1.0, 1.0])], 5.0);
        assert_eq!(last.moved_at, Some(0.0), "the order does not matter");
        last.see(&[(None, [3.0, 3.0]), (None, [1.4, 1.0])], 6.0);
        assert_eq!(last.moved_at, Some(6.0));
    }

    #[test]
    fn a_new_track_does_not_take_the_place_of_one_still_seen() {
        let mut last = LastSeen::default();
        last.see(&[(Some(1), [1.0, 1.0])], 0.0);
        // Someone else appears right next to track 1.
        let both = [(Some(1), [1.0, 1.0]), (Some(2), [1.1, 1.0])];
        last.see(&both, 5.0);
        assert_eq!(last.moved_at, Some(5.0), "a new person is a movement");
        last.see(&both, 10.0);
        assert_eq!(last.moved_at, Some(5.0), "nobody swaps places");
        let ids: Vec<_> = last.anchors.iter().map(|anchor| anchor.id).collect();
        assert_eq!(ids, [Some(1), Some(2)]);
    }
}
