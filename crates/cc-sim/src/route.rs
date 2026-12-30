//! Seeded walking routes that expand into dense keyframes.
// Used once the generator is wired into the scene loader.
#![allow(dead_code)]

use serde::Deserialize;

/// Time between generated keyframes, in milliseconds.
pub(crate) const STEP_MS: u64 = 50;
/// Shortest and longest time before the walker picks a new pace and curve.
const WANDER_MS: (f64, f64) = (2_000.0, 6_000.0);
/// Largest share of the turn rate used for gentle wandering curves.
const WANDER_TURN_SHARE: f64 = 0.4;

/// The floor area a generated route must stay in, from the floor corner at (0, 0).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Room {
    /// Extent along x in metres.
    pub(crate) width_m: f64,
    /// Extent along y in metres.
    pub(crate) depth_m: f64,
}

/// A generated route as written in a scene file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RouteConfig {
    seed: u64,
    start: [f64; 2],
    #[serde(default = "default_height")]
    height_m: f64,
    #[serde(default = "default_margin")]
    wall_margin_m: f64,
    #[serde(default = "default_min_speed")]
    min_speed_m_s: f64,
    #[serde(default = "default_max_speed")]
    max_speed_m_s: f64,
    #[serde(default = "default_accel")]
    max_accel_m_s2: f64,
    #[serde(default = "default_turn_rate")]
    max_turn_rate_deg_s: f64,
    #[serde(default)]
    stops: Vec<Stop>,
}

/// A period in which the occupant stands still.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stop {
    start_ms: u64,
    duration_ms: u64,
}

fn default_height() -> f64 {
    1.75
}
fn default_margin() -> f64 {
    0.3
}
fn default_min_speed() -> f64 {
    0.5
}
fn default_max_speed() -> f64 {
    1.4
}
fn default_accel() -> f64 {
    1.0
}
fn default_turn_rate() -> f64 {
    90.0
}

/// Why a route could not be built.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RouteError {
    /// A parameter is out of range; the text names it.
    Invalid(&'static str),
    /// The walker could not stay inside the room after this time in milliseconds.
    LeftRoom(u64),
}

impl RouteConfig {
    fn validate(&self, room: &Room, duration_ms: u64) -> Result<(), &'static str> {
        let positive = |value: f64| value.is_finite() && value > 0.0;
        if !positive(room.width_m) || !positive(room.depth_m) {
            return Err("room width and depth must be finite and positive");
        }
        if !positive(self.height_m) {
            return Err("height_m must be finite and positive");
        }
        if !self.wall_margin_m.is_finite() || self.wall_margin_m < 0.0 {
            return Err("wall_margin_m must be finite and not negative");
        }
        if !positive(self.min_speed_m_s)
            || !positive(self.max_speed_m_s)
            || self.max_speed_m_s < self.min_speed_m_s
        {
            return Err("speeds must be finite and positive, with min_speed_m_s <= max_speed_m_s");
        }
        if !positive(self.max_accel_m_s2) {
            return Err("max_accel_m_s2 must be finite and positive");
        }
        if !positive(self.max_turn_rate_deg_s) {
            return Err("max_turn_rate_deg_s must be finite and positive");
        }
        let [x, y] = self.start;
        let margin = self.wall_margin_m;
        if !(x >= margin && x <= room.width_m - margin && y >= margin && y <= room.depth_m - margin)
        {
            return Err("start must be inside the room, at least wall_margin_m from each wall");
        }
        // A U-turn at full speed needs twice the turning radius.
        let turn_diameter = 2.0 * self.max_speed_m_s / self.max_turn_rate_deg_s.to_radians();
        let usable = (room.width_m - 2.0 * margin).min(room.depth_m - 2.0 * margin);
        if usable < turn_diameter {
            return Err("room is too small for a U-turn at max_speed_m_s and max_turn_rate_deg_s");
        }
        let mut previous_end = 0;
        for stop in &self.stops {
            let end = stop.start_ms.checked_add(stop.duration_ms);
            if stop.duration_ms == 0
                || stop.start_ms < previous_end
                || end.is_none_or(|end| end > duration_ms)
            {
                return Err(
                    "stops must be non-empty, in order, not overlapping and inside the scene",
                );
            }
            previous_end = end.unwrap_or(duration_ms);
        }
        Ok(())
    }

    /// The fastest the walker may go during the segment from `start_ms` to
    /// `end_ms`: zero within a stop, and rising at `max_accel_m_s2` from the
    /// scene start and from the end of each stop, falling to zero before each stop.
    fn speed_cap(&self, start_ms: u64, end_ms: u64) -> f64 {
        let accel = self.max_accel_m_s2;
        let seconds = |ms: u64| ms as f64 / 1_000.0;
        let mut cap = accel * seconds(start_ms);
        for stop in &self.stops {
            let stop_end = stop.start_ms + stop.duration_ms;
            let limit = if end_ms <= stop.start_ms {
                accel * seconds(stop.start_ms - end_ms)
            } else if start_ms >= stop_end {
                accel * seconds(start_ms - stop_end)
            } else {
                0.0
            };
            cap = cap.min(limit);
        }
        cap
    }
}
