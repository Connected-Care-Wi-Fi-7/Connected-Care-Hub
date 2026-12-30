use std::f64::consts::{PI, TAU};

use cc_core::{CsiPoll, CsiSource};
use cc_sim::{Keyframe, Scene, SceneLoadError as Error, SimulatedSource};

const STEP_S: f64 = 0.05;
const EPSILON: f64 = 1e-9;

/// Walking limits shared by a test scene and its checks.
struct Limits {
    width_m: f64,
    depth_m: f64,
    margin_m: f64,
    min_speed: f64,
    max_speed: f64,
    min_accel: f64,
    accel: f64,
    decel: f64,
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
            min_accel_m_s2 = {}
            max_accel_m_s2 = {}
            max_decel_m_s2 = {}
            max_turn_rate_deg_s = {}
            stops = [{}]",
            self.width_m,
            self.depth_m,
            start[0],
            start[1],
            self.margin_m,
            self.min_speed,
            self.max_speed,
            self.min_accel,
            self.accel,
            self.decel,
            self.turn_rate_deg,
            stops.join(", ")
        )
    }

    /// Whether a segment starting at `time_s` may be slower than the minimum
    /// walking speed, because the occupant is starting, stopping or stopped.
    fn may_be_slow(&self, time_s: f64) -> bool {
        let ramp = self.min_speed / self.min_accel + 2.0 * STEP_S;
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
                let change = (speed - segments[index - 1].1) / STEP_S;
                let limit = if change > 0.0 { self.accel } else { self.decel };
                assert!(
                    change.abs() <= limit + 1e-6,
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
        min_accel: 0.3,
        accel: 1.0,
        decel: 2.0,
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

fn positions(scene: &Scene) -> Vec<(u64, u64, u64)> {
    scene.occupants()[0]
        .keyframes
        .iter()
        .map(|frame| (frame.time_ms, frame.x_m.to_bits(), frame.y_m.to_bits()))
        .collect()
}

fn stream_bits(scene: Scene) -> Vec<(u64, Vec<u64>)> {
    let mut source = SimulatedSource::new(scene, 30, 42).unwrap();
    let layout = source.session().layout.clone();
    let mut frames = Vec::new();
    while let CsiPoll::Frame(frame) = source.poll_frame().unwrap() {
        let bits = (0..layout.subcarrier_indices.len())
            .filter_map(|tone| frame.csi.get(&layout, 0, 0, tone).unwrap().as_ref())
            .flat_map(|value| [value.real.to_bits(), value.imaginary.to_bits()])
            .collect();
        frames.push((frame.captured_at_ns, bits));
    }
    frames
}

#[test]
fn same_seed_repeats_the_route_and_stream_bit_for_bit() {
    let limits = defaults();
    let toml = limits.scene(7, [1.0, 1.0], 40_000);
    assert_eq!(
        positions(&route_scene(&toml)),
        positions(&route_scene(&toml))
    );
    assert_eq!(
        stream_bits(route_scene(&toml)),
        stream_bits(route_scene(&toml))
    );

    let other = route_scene(&limits.scene(8, [1.0, 1.0], 40_000));
    assert_ne!(positions(&route_scene(&toml)), positions(&other));
    assert_ne!(stream_bits(route_scene(&toml)), stream_bits(other));
}

#[test]
fn occupant_holds_position_exactly_during_a_stop() {
    let limits = defaults();
    let scene = route_scene(&limits.scene(3, [2.5, 2.0], 60_000));
    let at = |time_ns| {
        let pose = scene.sample_at_ns(time_ns).unwrap().next().unwrap();
        (pose.x_m.to_bits(), pose.y_m.to_bits(), pose.height_m)
    };
    let held = at(20_000_000_000);
    for time_ns in (20_000_000_000..=35_000_000_000).step_by(33_333_333) {
        assert_eq!(at(time_ns), held, "moved at {time_ns} ns");
    }
    assert_ne!(at(37_000_000_000), held, "did not walk on after the stop");
}

#[test]
fn rejects_invalid_routes() {
    let valid = defaults().scene(1, [1.0, 1.0], 60_000);
    assert!(Scene::from_toml(&valid).is_ok());
    let error = |toml: &str| Scene::from_toml(toml).unwrap_err();

    let both = valid.replace("id = 1", "id = 1\nkeyframes = []");
    assert!(matches!(error(&both), Error::InvalidMovement(1)));
    let neither = "duration_ms = 1\n[[occupants]]\nid = 4";
    assert!(matches!(error(neither), Error::InvalidMovement(4)));
    let no_room = valid
        .replace("[room]", "")
        .replace("width_m = 5", "")
        .replace("depth_m = 4", "");
    assert!(matches!(error(&no_room), Error::MissingRoom(1)));
    assert!(matches!(
        error(&valid.replace("seed = 1", "seed = 1\ntypo = 2")),
        Error::Parse(_)
    ));
    let too_long = valid.replace("duration_ms = 60000", "duration_ms = 3600001");
    assert!(matches!(
        error(&too_long),
        Error::InvalidRoute { id: 1, .. }
    ));

    for (from, to) in [
        ("width_m = 5", "width_m = 0"),
        ("start = [1, 1]", "start = [0.1, 1]"),
        ("start = [1, 1]", "start = [4.9, 1]"),
        ("wall_margin_m = 0.3", "wall_margin_m = -0.1"),
        ("min_speed_m_s = 0.5", "min_speed_m_s = 0"),
        ("min_speed_m_s = 0.5", "min_speed_m_s = 2"),
        ("max_accel_m_s2 = 1", "max_accel_m_s2 = 0"),
        ("min_accel_m_s2 = 0.3", "min_accel_m_s2 = 1.5"),
        ("max_decel_m_s2 = 2", "max_decel_m_s2 = 0.5"),
        ("max_turn_rate_deg_s = 90", "max_turn_rate_deg_s = nan"),
        // A U-turn at 1.4 m/s and 30°/s needs 5.3 m.
        ("max_turn_rate_deg_s = 90", "max_turn_rate_deg_s = 30"),
        ("duration_ms = 15000 }", "duration_ms = 0 }"),
        ("duration_ms = 15000 }", "duration_ms = 50000 }"),
    ] {
        let toml = valid.replace(from, to);
        assert_ne!(toml, valid, "{from} not found");
        assert!(
            matches!(error(&toml), Error::InvalidRoute { id: 1, .. }),
            "{to} was accepted"
        );
    }
    let overlapping = valid.replace(
        "stops = [",
        "stops = [{ start_ms = 1000, duration_ms = 30000 }, ",
    );
    assert!(matches!(
        error(&overlapping),
        Error::InvalidRoute { id: 1, .. }
    ));
}

#[test]
fn seeds_start_and_stop_at_different_rates() {
    let limits = defaults();
    // Each speed is capped by the ramp, so speed over time gives its rate.
    let rates = |seed| {
        let scene = route_scene(&limits.scene(seed, [2.5, 2.0], 60_000));
        let frames = &scene.occupants()[0].keyframes;
        let speed = |index: usize| {
            let (a, b) = (&frames[index], &frames[index + 1]);
            (b.x_m - a.x_m).hypot(b.y_m - a.y_m) / STEP_S
        };
        // The step from 50 to 100 ms runs at the start rate × 0.05 s, and the
        // step ending 50 ms before the stop at the slowing rate × 0.05 s.
        let before_stop = (20_000 / 50) - 2;
        (speed(1) / STEP_S, speed(before_stop) / STEP_S)
    };
    let all: Vec<(f64, f64)> = (0..50).map(rates).collect();
    for &(start, stop) in &all {
        assert!(
            (0.3 - 1e-9..=1.0 + 1e-9).contains(&start),
            "start rate {start}"
        );
        assert!(
            stop >= start - 1e-9 && stop <= 2.0 + 1e-9,
            "stop {stop} after start {start}"
        );
    }
    let spread = |rate: fn(&(f64, f64)) -> f64| {
        all.iter()
            .map(rate)
            .fold((f64::MAX, 0.0_f64), |(l, h), r| (l.min(r), h.max(r)))
    };
    let (low, high) = spread(|pair| pair.0);
    assert!(
        low < 0.4 && high > 0.9,
        "start rates only span {low} to {high}"
    );
    let (low, high) = spread(|pair| pair.1);
    assert!(
        low < 0.8 && high > 1.5,
        "stop rates only span {low} to {high}"
    );
}
