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
