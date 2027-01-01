//! Seeded walking routes that expand into dense keyframes.

use std::f64::consts::{PI, TAU};

use serde::Deserialize;

use crate::{Keyframe, signal::mix64};

/// Time between generated keyframes, in milliseconds.
pub(crate) const STEP_MS: u64 = 50;
/// Shortest and longest time before the walker picks a new pace and curve.
const WANDER_MS: (f64, f64) = (2_000.0, 6_000.0);
/// Largest share of the turn rate used for gentle wandering curves.
const WANDER_TURN_SHARE: f64 = 0.4;
/// How long a random fall keeps the occupant on the floor before they get up.
const RANDOM_DOWN_MS: u64 = 5_000;
/// Walking time kept clear before and after each random fall, so the
/// occupant is moving when they fall and the classifier's cooldown has passed.
const RANDOM_FALL_GAP_MS: u64 = 3_000;
/// Draws tried for each random fall before giving up.
const RANDOM_FALL_TRIES: usize = 1_000;
/// Mixed into the route seed for the random fall times, so they do not
/// change the walk's own draws.
const FALL_STREAM: u64 = 0xfa11;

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
    pub(crate) seed: u64,
    start: [f64; 2],
    #[serde(default = "default_height")]
    height_m: f64,
    #[serde(default = "default_margin")]
    wall_margin_m: f64,
    #[serde(default = "default_min_speed")]
    min_speed_m_s: f64,
    #[serde(default = "default_max_speed")]
    max_speed_m_s: f64,
    #[serde(default = "default_min_accel")]
    min_accel_m_s2: f64,
    #[serde(default = "default_accel")]
    max_accel_m_s2: f64,
    #[serde(default = "default_decel")]
    max_decel_m_s2: f64,
    #[serde(default = "default_turn_rate")]
    max_turn_rate_deg_s: f64,
    #[serde(default)]
    stops: Vec<Stop>,
    #[serde(default)]
    falls: Vec<Fall>,
    #[serde(default)]
    random_falls: u32,
}

/// A period in which the occupant stands still.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stop {
    start_ms: u64,
    duration_ms: u64,
}

/// A fall: the occupant halts, drops to the floor with a small slide, stays
/// down and then gets back up. The defaults match `fall.toml`.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Fall {
    start_ms: u64,
    #[serde(default = "default_fall_ms")]
    fall_ms: u64,
    /// Time on the floor; `None` stays down until the scene ends.
    down_ms: Option<u64>,
    #[serde(default = "default_rise_ms")]
    rise_ms: u64,
    #[serde(default = "default_shift")]
    shift_m: f64,
    #[serde(default = "default_low_height")]
    low_height_m: f64,
}

impl Fall {
    /// A random fall at `start_ms` with the default shape.
    fn random(start_ms: u64) -> Self {
        Self {
            start_ms,
            fall_ms: default_fall_ms(),
            down_ms: Some(RANDOM_DOWN_MS),
            rise_ms: default_rise_ms(),
            shift_m: default_shift(),
            low_height_m: default_low_height(),
        }
    }

    /// When the drop ends and the occupant lands.
    fn landed_ms(&self) -> u64 {
        self.start_ms.saturating_add(self.fall_ms)
    }

    /// When the occupant is standing again, or `None` if they stay down.
    fn standing_ms(&self) -> Option<u64> {
        let down = self.down_ms?;
        Some(
            self.landed_ms()
                .saturating_add(down)
                .saturating_add(self.rise_ms),
        )
    }

    /// The times at which the fall changes phase.
    fn boundaries(&self) -> impl Iterator<Item = u64> {
        let up = self
            .down_ms
            .map(|down| self.landed_ms().saturating_add(down));
        [
            Some(self.start_ms),
            Some(self.landed_ms()),
            up,
            self.standing_ms(),
        ]
        .into_iter()
        .flatten()
    }

    /// The occupant's height at `time_ms`, or `None` outside the fall.
    fn height_at(&self, time_ms: u64, standing_m: f64) -> Option<f64> {
        let blend = |from: f64, to: f64, done: u64, total: u64| {
            from + (to - from) * done as f64 / total as f64
        };
        let low = self.low_height_m;
        if time_ms < self.start_ms || self.standing_ms().is_some_and(|end| time_ms > end) {
            return None;
        }
        if time_ms < self.landed_ms() {
            return Some(blend(
                standing_m,
                low,
                time_ms - self.start_ms,
                self.fall_ms,
            ));
        }
        let rise_start = self.down_ms.map(|down| self.landed_ms() + down);
        Some(match rise_start {
            Some(rise) if time_ms > rise => blend(low, standing_m, time_ms - rise, self.rise_ms),
            _ => low,
        })
    }
}

/// When a generated fall starts and when its drop ends, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FallTimes {
    pub(crate) start_ms: u64,
    pub(crate) landed_ms: u64,
}

/// A generated route: its keyframes and the falls in it.
pub(crate) struct Generated {
    pub(crate) keyframes: Vec<Keyframe>,
    pub(crate) falls: Vec<FallTimes>,
}

fn default_fall_ms() -> u64 {
    250
}
fn default_rise_ms() -> u64 {
    2_000
}
fn default_shift() -> f64 {
    0.5
}
fn default_low_height() -> f64 {
    0.25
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
fn default_min_accel() -> f64 {
    0.3
}
fn default_accel() -> f64 {
    1.0
}
fn default_decel() -> f64 {
    2.0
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
        if !positive(self.min_accel_m_s2)
            || !positive(self.max_accel_m_s2)
            || !positive(self.max_decel_m_s2)
            || self.max_accel_m_s2 < self.min_accel_m_s2
            || self.max_decel_m_s2 < self.max_accel_m_s2
        {
            return Err("accelerations must be finite and positive, with \
                 min_accel_m_s2 <= max_accel_m_s2 <= max_decel_m_s2");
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
        if self.random_falls > 0 && !self.falls.is_empty() {
            return Err("use either falls or random_falls, not both");
        }
        Ok(())
    }

    /// Checks the shape of each fall and that it ends inside the scene.
    fn validate_falls(&self, falls: &[Fall], duration_ms: u64) -> Result<(), &'static str> {
        for fall in falls {
            if fall.fall_ms == 0 || fall.rise_ms == 0 {
                return Err("fall_ms and rise_ms must be greater than zero");
            }
            if !fall.shift_m.is_finite() || fall.shift_m < 0.0 {
                return Err("shift_m must be finite and not negative");
            }
            if !(fall.low_height_m.is_finite()
                && fall.low_height_m > 0.0
                && fall.low_height_m < self.height_m)
            {
                return Err("low_height_m must be finite, positive and below height_m");
            }
            if fall.standing_ms().unwrap_or(fall.landed_ms()) > duration_ms {
                return Err("falls must end inside the scene");
            }
        }
        Ok(())
    }

    /// The periods in which the occupant does not walk, stops and falls
    /// together, in time order. A fall that stays down lasts to the scene end.
    fn holds(&self, falls: &[Fall], duration_ms: u64) -> Result<Vec<[u64; 2]>, &'static str> {
        let stops = self
            .stops
            .iter()
            .map(|stop| [stop.start_ms, stop.start_ms + stop.duration_ms]);
        let falls = falls
            .iter()
            .map(|fall| [fall.start_ms, fall.standing_ms().unwrap_or(duration_ms)]);
        let mut holds: Vec<[u64; 2]> = stops.chain(falls).collect();
        holds.sort_unstable();
        if holds.windows(2).any(|pair| pair[1][0] < pair[0][1]) {
            return Err("falls must not overlap each other or a stop");
        }
        Ok(holds)
    }

    /// The falls written in the file, or `random_falls` placed from the seed:
    /// each away from stops and other falls by [`RANDOM_FALL_GAP_MS`].
    fn falls(&self, id: u64, duration_ms: u64) -> Result<Vec<Fall>, &'static str> {
        if self.random_falls == 0 {
            return Ok(self.falls.clone());
        }
        let span = Fall::random(0).standing_ms().unwrap_or(0);
        let gap = RANDOM_FALL_GAP_MS;
        let mut rng = Rng(mix64(self.seed) ^ mix64(id) ^ mix64(FALL_STREAM));
        let mut taken: Vec<[u64; 2]> = self
            .stops
            .iter()
            .map(|stop| [stop.start_ms, stop.start_ms + stop.duration_ms])
            .collect();
        let latest = duration_ms
            .checked_sub(span + gap)
            .filter(|&late| late > gap);
        let latest = latest.ok_or("the scene is too short for random_falls")?;
        let mut falls = Vec::new();
        for _ in 0..self.random_falls {
            let start = (0..RANDOM_FALL_TRIES)
                .map(|_| rng.between(gap as f64, latest as f64) as u64)
                .find(|&start| {
                    let [low, high] = [start - gap, start + span + gap];
                    taken.iter().all(|&[from, to]| high <= from || low >= to)
                })
                .ok_or("random_falls do not fit between the stops")?;
            taken.push([start, start + span]);
            falls.push(Fall::random(start));
        }
        falls.sort_unstable_by_key(|fall| fall.start_ms);
        Ok(falls)
    }

    /// Draws seeded rates for speeding up and slowing down: speeding up from
    /// `min_accel_m_s2` to `max_accel_m_s2`, then slowing from that rate to
    /// `max_decel_m_s2`, so a walker never slows more gently than it sped up.
    fn rates(&self, rng: &mut Rng) -> [f64; 2] {
        let speeding_up = rng.between(self.min_accel_m_s2, self.max_accel_m_s2);
        [speeding_up, rng.between(speeding_up, self.max_decel_m_s2)]
    }

    /// Expands the route into keyframes every [`STEP_MS`], ending at `duration_ms`.
    ///
    /// The walker wanders until a wall is near. Before each wandering step it
    /// checks that a full-rate turn, slowing to the minimum speed, could still
    /// follow inside the room; if not, it makes that turn, which it has already
    /// checked, until it faces open floor or has turned half a circle.
    pub(crate) fn generate(
        &self,
        id: u64,
        room: &Room,
        duration_ms: u64,
    ) -> Result<Generated, RouteError> {
        self.validate(room, duration_ms)
            .map_err(RouteError::Invalid)?;
        let falls = self.falls(id, duration_ms).map_err(RouteError::Invalid)?;
        self.validate_falls(&falls, duration_ms)
            .map_err(RouteError::Invalid)?;
        let holds = self
            .holds(&falls, duration_ms)
            .map_err(RouteError::Invalid)?;
        let margin = self.wall_margin_m;
        let mut rng = Rng(mix64(self.seed) ^ mix64(id));
        // One pair for the scene start and one for each restart after a stop
        // or fall. A hold is slowed into at the slowing rate of the pair before it.
        let pairs: Vec<[f64; 2]> = (0..=holds.len()).map(|_| self.rates(&mut rng)).collect();
        let start_accel = pairs[0][0];
        let ramps = pairs
            .windows(2)
            .map(|pair| [pair[0][1], pair[1][0]])
            .collect();
        let mut boundaries: Vec<u64> = falls.iter().flat_map(Fall::boundaries).collect();
        boundaries.sort_unstable();
        let walk = Walk {
            route: self,
            start_accel,
            holds,
            ramps,
            boundaries,
            bounds: [
                [margin, room.width_m - margin],
                [margin, room.depth_m - margin],
            ],
            max_turn: self.max_turn_rate_deg_s.to_radians(),
            duration_ms,
        };
        // Set off roughly towards the middle of the room, so a start by a wall
        // does not face straight into it. Prefer the random heading, but fall
        // back towards facing the middle if the walker could not turn away from
        // a nearby wall in time.
        let set_off = |walker: Walker, offset: f64, start_ms: u64| {
            let [x, y] = walker.position;
            let inwards = (room.depth_m / 2.0 - y).atan2(room.width_m / 2.0 - x);
            let facing = |offset: f64| Walker {
                heading: wrap(inwards + offset),
                ..walker
            };
            [offset, offset / 2.0, 0.0]
                .into_iter()
                .map(facing)
                .find(|walker| walk.escape(walker, start_ms).is_some())
                .unwrap_or_else(|| facing(0.0))
        };
        let pace = rng.between(self.min_speed_m_s, self.max_speed_m_s);
        let offset = rng.between(-PI / 3.0, PI / 3.0);
        let start = Walker {
            position: self.start,
            heading: 0.0,
            pace,
            accel: start_accel,
        };
        let mut walker = set_off(start, offset, 0);
        let mut target_pace = walker.pace;
        let mut wander_turn = 0.0;
        let mut next_wander_ms = 0;
        // The turn direction of a manoeuvre in progress and how far it has turned.
        let mut escape: Option<(f64, f64)> = None;

        let keyframe = |time_ms, [x_m, y_m]: [f64; 2]| Keyframe {
            time_ms,
            x_m,
            y_m,
            height_m: falls
                .iter()
                .find_map(|fall| fall.height_at(time_ms, self.height_m))
                .unwrap_or(self.height_m),
        };
        // The slide of each fall, fixed when it starts.
        let mut slides: Vec<[f64; 2]> = vec![[0.0; 2]; falls.len()];
        let mut keyframes = vec![keyframe(0, walker.position)];
        let mut start_ms = 0;
        while start_ms < duration_ms {
            let end_ms = walk.step_end(start_ms);
            if falls
                .iter()
                .any(|fall| fall.standing_ms() == Some(start_ms))
            {
                // Back on their feet, the occupant sets off again as at the
                // scene start, since the slide may have left them facing a wall.
                walker = set_off(walker, rng.between(-PI / 3.0, PI / 3.0), start_ms);
                escape = None;
                next_wander_ms = start_ms;
            }
            if start_ms >= next_wander_ms {
                target_pace = rng.between(self.min_speed_m_s, self.max_speed_m_s);
                let [speeding_up, slowing] = self.rates(&mut rng);
                walker.accel = if target_pace > walker.pace {
                    speeding_up
                } else {
                    slowing
                };
                wander_turn = rng.between(-WANDER_TURN_SHARE, WANDER_TURN_SHARE) * walk.max_turn;
                let wait = rng.between(WANDER_MS.0, WANDER_MS.1) as u64;
                next_wander_ms = start_ms + wait;
            }
            if escape.is_none() {
                let next = walk.advance(&walker, Turn::Rate(wander_turn), target_pace, start_ms);
                // Nothing moves while the speed cap is zero, so there is nothing to check.
                let still = walk.cap(start_ms) == 0.0;
                if still
                    || (inside(next.position, walk.bounds) && walk.escape(&next, end_ms).is_some())
                {
                    walker = next;
                } else {
                    // The previous step checked that this turn is possible.
                    let side = walk.escape(&walker, start_ms).unwrap_or(1.0);
                    escape = Some((side, 0.0));
                }
            }
            if let Some((side, turned)) = escape {
                let next = walk.advance(&walker, Turn::Full(side), self.min_speed_m_s, start_ms);
                let turned = turned + wrap(next.heading - walker.heading).abs();
                walker = next;
                target_pace = self.min_speed_m_s;
                escape = (turned < PI && !walk.clear(&walker)).then_some((side, turned));
                if escape.is_none() {
                    // Pick a fresh pace and curve once clear of the wall.
                    next_wander_ms = end_ms;
                }
            }
            for (fall, slide) in falls.iter().zip(&mut slides) {
                if start_ms == fall.start_ms {
                    // Slide along the heading, but no further than the wall margin.
                    let room = exit_distance(walker.position, walker.heading, walk.bounds);
                    // Keep clear of rounding that would put the slide past the margin.
                    let length = fall.shift_m.min((room - 1e-6).max(0.0));
                    *slide = [walker.heading.cos(), walker.heading.sin()].map(|d| d * length);
                }
                if start_ms >= fall.start_ms && end_ms <= fall.landed_ms() {
                    let share = (end_ms - start_ms) as f64 / fall.fall_ms as f64;
                    for (coordinate, step) in walker.position.iter_mut().zip(*slide) {
                        *coordinate += step * share;
                    }
                }
            }
            if !inside(walker.position, walk.bounds) {
                return Err(RouteError::LeftRoom(start_ms));
            }
            keyframes.push(keyframe(end_ms, walker.position));
            start_ms = end_ms;
        }
        let falls = falls
            .iter()
            .map(|fall| FallTimes {
                start_ms: fall.start_ms,
                landed_ms: fall.landed_ms(),
            })
            .collect();
        Ok(Generated { keyframes, falls })
    }
}

/// Where the walker is, which way it faces, the speed it is settling on and
/// how quickly it is changing to that speed.
#[derive(Clone, Copy)]
struct Walker {
    position: [f64; 2],
    heading: f64,
    pace: f64,
    /// Rate of the current change of pace, in metres per second squared.
    accel: f64,
}

/// How the heading changes during one step.
#[derive(Clone, Copy)]
enum Turn {
    /// Radians per second.
    Rate(f64),
    /// The full turn rate, towards +1 (anticlockwise) or -1.
    Full(f64),
}

/// One route's fixed walking limits.
struct Walk<'a> {
    route: &'a RouteConfig,
    /// Rate of speeding up from rest at the scene start.
    start_accel: f64,
    /// Start and end of each stop and fall, in time order.
    holds: Vec<[u64; 2]>,
    /// Rates of slowing into and speeding up out of each hold, in hold order.
    ramps: Vec<[f64; 2]>,
    /// Fall phase changes, in time order; steps end on them.
    boundaries: Vec<u64>,
    bounds: [[f64; 2]; 2],
    max_turn: f64,
    duration_ms: u64,
}

impl Walk<'_> {
    fn step_end(&self, start_ms: u64) -> u64 {
        let boundary = self.boundaries.iter().find(|&&time| time > start_ms);
        (start_ms + STEP_MS)
            .min(self.duration_ms)
            .min(boundary.copied().unwrap_or(u64::MAX))
    }

    /// The fastest the walker may go during the step from `start_ms`: zero
    /// within a stop, rising from the scene start and the end of each stop, and
    /// falling to zero before each stop, each at its own seeded rate.
    fn cap(&self, start_ms: u64) -> f64 {
        let end_ms = self.step_end(start_ms);
        let seconds = |ms: u64| ms as f64 / 1_000.0;
        let mut cap = self.start_accel * seconds(start_ms);
        for (&[stop_start, stop_end], [slow, speed_up]) in self.holds.iter().zip(&self.ramps) {
            let limit = if end_ms <= stop_start {
                slow * seconds(stop_start - end_ms)
            } else if start_ms >= stop_end {
                speed_up * seconds(start_ms - stop_end)
            } else {
                0.0
            };
            cap = cap.min(limit);
        }
        cap
    }

    /// Moves the walker through the step starting at `start_ms`. A walker
    /// held still by the speed cap does not change at all. Otherwise the pace
    /// moves towards `target_pace` at the walker's rate, or slows at the
    /// maximum rate while turning away from a wall.
    fn advance(&self, walker: &Walker, turn: Turn, target_pace: f64, start_ms: u64) -> Walker {
        let dt = (self.step_end(start_ms) - start_ms) as f64 / 1_000.0;
        let speed = walker.pace.min(self.cap(start_ms));
        let mut next = *walker;
        if speed > 0.0 {
            let change = match turn {
                Turn::Rate(rate) => rate.clamp(-self.max_turn, self.max_turn) * dt,
                Turn::Full(side) => side * self.max_turn * dt,
            };
            next.heading = wrap(walker.heading + change);
            next.position[0] += speed * dt * next.heading.cos();
            next.position[1] += speed * dt * next.heading.sin();
            let accel = match turn {
                Turn::Rate(_) => walker.accel,
                Turn::Full(_) => self.route.max_decel_m_s2,
            };
            let pace_step = accel * dt;
            next.pace += (target_pace - walker.pace).clamp(-pace_step, pace_step);
        }
        next
    }

    /// Whether the floor ahead is at least a full-speed turning circle wide.
    fn clear(&self, walker: &Walker) -> bool {
        let diameter = 2.0 * self.route.max_speed_m_s / self.max_turn;
        exit_distance(walker.position, walker.heading, self.bounds) >= diameter
    }

    /// The side of a full-rate turn from `start_ms` that stays inside the room
    /// until the walker faces open floor, has turned half a circle or the scene ends.
    fn escape(&self, walker: &Walker, start_ms: u64) -> Option<f64> {
        [1.0, -1.0].into_iter().find(|&side| {
            let (mut current, mut time_ms, mut turned) = (*walker, start_ms, 0.0);
            // Take at least one step: open floor ahead says nothing about the side
            // the walker is turning towards.
            let mut first = true;
            while (first || (turned < PI && !self.clear(&current))) && time_ms < self.duration_ms {
                first = false;
                let next = self.advance(
                    &current,
                    Turn::Full(side),
                    self.route.min_speed_m_s,
                    time_ms,
                );
                if !inside(next.position, self.bounds) {
                    return false;
                }
                turned += wrap(next.heading - current.heading).abs();
                current = next;
                time_ms = self.step_end(time_ms);
            }
            true
        })
    }
}

/// Distance along `heading` from `position` to the edge of `bounds`.
fn exit_distance(position: [f64; 2], heading: f64, bounds: [[f64; 2]; 2]) -> f64 {
    let direction = [heading.cos(), heading.sin()];
    (0..2)
        .map(|axis| {
            let [low, high] = bounds[axis];
            match direction[axis] {
                d if d > 0.0 => (high - position[axis]) / d,
                d if d < 0.0 => (low - position[axis]) / d,
                _ => f64::INFINITY,
            }
        })
        .fold(f64::INFINITY, f64::min)
}

fn inside(position: [f64; 2], bounds: [[f64; 2]; 2]) -> bool {
    (0..2).all(|axis| (bounds[axis][0]..=bounds[axis][1]).contains(&position[axis]))
}

/// Wraps an angle into [-π, π).
fn wrap(angle: f64) -> f64 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// SplitMix64, the same generator the signal noise uses.
struct Rng(u64);

impl Rng {
    fn between(&mut self, low: f64, high: f64) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let unit = (mix64(self.0) >> 11) as f64 / ((1_u64 << 53) as f64);
        low + unit * (high - low)
    }
}
