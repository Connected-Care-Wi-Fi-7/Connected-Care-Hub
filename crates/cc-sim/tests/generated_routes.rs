use std::f64::consts::{PI, TAU};

use cc_sim::{Keyframe, Scene};

const STEP_S: f64 = 0.05;
const EPSILON: f64 = 1e-9;

/// Walking limits shared by a test scene and its checks.
struct Limits {
    width_m: f64,
    depth_m: f64,
    margin_m: f64,
    min_speed: f64,
    max_speed: f64,
    accel: f64,
    turn_rate_deg: f64,
    /// Stop start and end times in seconds.
    stops: Vec<(f64, f64)>,
}

impl Limits {
    fn scene(&self, seed: u64, start: [f64; 2], duration_ms: u64) -> String {
        let stops: Vec<String> = self
            .stops
            .iter()
            .map(|(start, end)| {
                format!(
                    "{{ start_ms = {}, duration_ms = {} }}",
                    (start * 1_000.0) as u64,
                    ((end - start) * 1_000.0) as u64
                )
            })
            .collect();
        format!(
            "duration_ms = {duration_ms}
            [room]
            width_m = {}
            depth_m = {}
            [[occupants]]
            id = 1
            [occupants.route]
            seed = {seed}
            start = [{}, {}]
            wall_margin_m = {}
            min_speed_m_s = {}
            max_speed_m_s = {}
            max_accel_m_s2 = {}
            max_turn_rate_deg_s = {}
            stops = [{}]",
            self.width_m,
            self.depth_m,
            start[0],
            start[1],
            self.margin_m,
            self.min_speed,
            self.max_speed,
            self.accel,
            self.turn_rate_deg,
            stops.join(", ")
        )
    }

    /// Whether a segment starting at `time_s` may be slower than the minimum
    /// walking speed, because the occupant is starting, stopping or stopped.
    fn may_be_slow(&self, time_s: f64) -> bool {
        let ramp = self.min_speed / self.accel + 2.0 * STEP_S;
        time_s < ramp
            || self
                .stops
                .iter()
                .any(|&(start, end)| time_s > start - ramp && time_s < end + ramp)
    }

    fn check(&self, keyframes: &[Keyframe], label: &str) {
        for frame in keyframes {
            let (x, y) = (frame.x_m, frame.y_m);
            assert!(
                x >= self.margin_m
                    && x <= self.width_m - self.margin_m
                    && y >= self.margin_m
                    && y <= self.depth_m - self.margin_m,
                "{label}: ({x}, {y}) at {} ms is outside the margin",
                frame.time_ms
            );
            assert_eq!(frame.height_m, 1.75, "{label}: height changed");
        }
        let segments: Vec<(f64, f64, f64)> = keyframes
            .windows(2)
            .map(|pair| {
                let dt = (pair[1].time_ms - pair[0].time_ms) as f64 / 1_000.0;
                let (dx, dy) = (pair[1].x_m - pair[0].x_m, pair[1].y_m - pair[0].y_m);
                (
                    pair[0].time_ms as f64 / 1_000.0,
                    dx.hypot(dy) / dt,
                    dy.atan2(dx),
                )
            })
            .collect();
        let max_turn = self.turn_rate_deg.to_radians() * STEP_S + EPSILON;
        let mut last_heading: Option<f64> = None;
        for (index, &(time_s, speed, heading)) in segments.iter().enumerate() {
            assert!(
                speed <= self.max_speed + EPSILON,
                "{label}: {speed} m/s at {time_s} s"
            );
            assert!(
                speed >= self.min_speed - EPSILON || self.may_be_slow(time_s),
                "{label}: {speed} m/s at {time_s} s is below the walking range"
            );
            if index > 0 {
                let change = (speed - segments[index - 1].1).abs() / STEP_S;
                assert!(
                    change <= self.accel + 1e-6,
                    "{label}: {change} m/s² at {time_s} s"
                );
            }
            if speed > EPSILON {
                if let Some(last) = last_heading {
                    let turn = ((heading - last + PI).rem_euclid(TAU) - PI).abs();
                    assert!(turn <= max_turn, "{label}: turned {turn} rad at {time_s} s");
                }
                last_heading = Some(heading);
            }
        }
    }
}

fn defaults() -> Limits {
    Limits {
        width_m: 5.0,
        depth_m: 4.0,
        margin_m: 0.3,
        min_speed: 0.5,
        max_speed: 1.4,
        accel: 1.0,
        turn_rate_deg: 90.0,
        stops: vec![(20.0, 35.0)],
    }
}

fn route_scene(toml: &str) -> Scene {
    Scene::from_toml(toml).unwrap()
}

#[test]
fn routes_stay_in_bounds_and_walk_believably_over_many_seeds() {
    let limits = defaults();
    for seed in 0..500 {
        // Spread the start across the room, including right at the margin.
        let fraction = (seed % 7) as f64 / 6.0;
        let start = [
            0.3 + fraction * 4.4,
            0.3 + ((seed / 7) % 5) as f64 / 4.0 * 3.4,
        ];
        let scene = limits.scene(seed, start, 60_000);
        limits.check(
            &route_scene(&scene).occupants()[0].keyframes,
            &format!("seed {seed}"),
        );
    }
}

#[test]
fn routes_fit_the_smallest_room_the_loader_accepts() {
    // A usable square just wider than a full-speed U-turn at 90°/s.
    let side = 2.0 * 0.3 + 2.0 * 1.4 / 90_f64.to_radians() + 0.01;
    let limits = Limits {
        width_m: side,
        depth_m: side,
        stops: vec![],
        ..defaults()
    };
    for seed in 0..200 {
        let scene = limits.scene(seed, [side / 2.0, side / 2.0], 30_000);
        let scene = route_scene(&scene);
        limits.check(
            &scene.occupants()[0].keyframes,
            &format!("small room, seed {seed}"),
        );
    }
}
