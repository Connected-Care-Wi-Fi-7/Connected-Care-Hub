//! Falls in generated routes (#121): shape, seeded placement and validation.

use cc_sim::{Keyframe, Scene, SceneFall, SceneLoadError as Error};

const STANDING_M: f64 = 1.75;
const LOW_M: f64 = 0.25;
const EPSILON: f64 = 1e-9;

/// A 5 m by 4 m room with one route occupant and `extra` route keys.
fn scene_text(seed: u64, duration_ms: u64, extra: &str) -> String {
    format!(
        "duration_ms = {duration_ms}
        [room]
        width_m = 5.0
        depth_m = 4.0
        [[occupants]]
        id = 1
        [occupants.route]
        seed = {seed}
        start = [1.0, 1.0]
        {extra}"
    )
}

fn load(seed: u64, duration_ms: u64, extra: &str) -> Scene {
    Scene::from_toml(&scene_text(seed, duration_ms, extra)).unwrap()
}

fn frame_at(scene: &Scene, time_ms: u64) -> &Keyframe {
    let keyframes = &scene.occupants()[0].keyframes;
    keyframes.iter().find(|k| k.time_ms == time_ms).unwrap()
}

fn distance(a: &Keyframe, b: &Keyframe) -> f64 {
    (a.x_m - b.x_m).hypot(a.y_m - b.y_m)
}

/// Keyframes stay inside the 0.3 m wall margin and between the low and standing heights.
fn assert_in_bounds(scene: &Scene, label: &str) {
    for k in &scene.occupants()[0].keyframes {
        assert!(
            (0.3 - EPSILON..=4.7 + EPSILON).contains(&k.x_m)
                && (0.3 - EPSILON..=3.7 + EPSILON).contains(&k.y_m),
            "{label}: ({}, {}) at {} ms",
            k.x_m,
            k.y_m,
            k.time_ms
        );
        assert!((LOW_M - EPSILON..=STANDING_M + EPSILON).contains(&k.height_m));
    }
}

#[test]
fn a_fall_halts_drops_slides_stays_down_and_gets_up() {
    let scene = load(
        1,
        30_000,
        "falls = [{ start_ms = 10010, down_ms = 5000, rise_ms = 2000 }]",
    );
    assert_eq!(
        scene.falls(),
        [SceneFall {
            occupant_id: 1,
            start_ms: 10_010,
            landed_ms: 10_260
        }]
    );
    // Steps end on each phase change, even off the 50 ms grid.
    let start = frame_at(&scene, 10_010);
    let before = frame_at(&scene, 10_000);
    assert_eq!(start.height_m, STANDING_M);
    assert!(distance(before, start) < 0.01, "still walking at the fall");
    let landed = frame_at(&scene, 10_260);
    assert_eq!(landed.height_m, LOW_M);
    let slide = distance(start, landed);
    assert!(slide > EPSILON && slide <= 0.5 + EPSILON, "slide {slide} m");
    // Down for 5 s without moving, then up over 2 s, then walking on.
    let rising = frame_at(&scene, 15_260);
    assert_eq!(rising.height_m, LOW_M);
    assert_eq!(distance(landed, rising), 0.0);
    let halfway = frame_at(&scene, 16_260).height_m;
    assert!((halfway - (LOW_M + STANDING_M) / 2.0).abs() < 1e-6);
    let standing = frame_at(&scene, 17_260);
    assert_eq!(standing.height_m, STANDING_M);
    assert!(
        distance(standing, frame_at(&scene, 25_010)) > 1.0,
        "walks on"
    );
}

#[test]
fn a_fall_without_down_ms_stays_down_to_the_scene_end() {
    let scene = load(2, 20_000, "falls = [{ start_ms = 8000, fall_ms = 400 }]");
    let keyframes = &scene.occupants()[0].keyframes;
    let landed = frame_at(&scene, 8_400);
    for k in keyframes.iter().filter(|k| k.time_ms >= 8_400) {
        assert_eq!(k.height_m, LOW_M);
        assert_eq!(distance(k, landed), 0.0);
    }
    assert!(
        keyframes
            .iter()
            .filter(|k| k.time_ms <= 8_000)
            .all(|k| k.height_m == STANDING_M)
    );
}

#[test]
fn random_falls_repeat_for_a_seed_and_differ_between_seeds() {
    let falls = |seed| load(seed, 90_000, "random_falls = 2").falls().to_vec();
    assert_eq!(falls(1), falls(1));
    assert_ne!(falls(1), falls(2));
    for seed in 0..200 {
        let scene = load(seed, 90_000, "random_falls = 2");
        assert_in_bounds(&scene, &format!("seed {seed}"));
        let falls = scene.falls();
        assert_eq!(falls.len(), 2);
        // Walking time before, between and after: 3 s gaps, 7.25 s per fall.
        assert!(falls[0].start_ms >= 3_000);
        assert!(falls[1].start_ms >= falls[0].start_ms + 7_250 + 3_000);
        assert!(falls[1].start_ms + 7_250 + 3_000 <= 90_000);
        for fall in falls {
            assert_eq!(frame_at(&scene, fall.landed_ms).height_m, LOW_M);
        }
    }
}

#[test]
fn routes_without_falls_list_none_and_keep_standing_height() {
    let plain = load(5, 60_000, "");
    assert!(plain.falls().is_empty());
    let keyframes = &plain.occupants()[0].keyframes;
    assert!(keyframes.iter().all(|k| k.height_m == STANDING_M));
}

#[test]
fn random_falls_keep_clear_of_stops() {
    let stops = "stops = [{ start_ms = 20000, duration_ms = 30000 }]";
    for seed in 0..50 {
        let scene = load(seed, 90_000, &format!("{stops}\nrandom_falls = 2"));
        for fall in scene.falls() {
            let end = fall.start_ms + 7_250;
            assert!(end + 3_000 <= 20_000 || fall.start_ms >= 50_000 + 3_000);
        }
    }
}

#[test]
fn rejects_invalid_falls() {
    let error = |extra: &str| {
        let text = scene_text(1, 30_000, extra);
        match Scene::from_toml(&text).unwrap_err() {
            Error::InvalidRoute { id: 1, reason } => reason,
            other => panic!("{extra}: {other:?}"),
        }
    };
    let cases = [
        (
            "falls = [{ start_ms = 1000, down_ms = 1000 }, { start_ms = 3000, down_ms = 1000 }]",
            "overlap",
        ),
        (
            "stops = [{ start_ms = 5000, duration_ms = 1000 }]\n\
             falls = [{ start_ms = 4000, down_ms = 500 }]",
            "overlap",
        ),
        (
            "falls = [{ start_ms = 1000 }, { start_ms = 20000 }]",
            "overlap",
        ),
        (
            "falls = [{ start_ms = 29000, down_ms = 1000 }]",
            "inside the scene",
        ),
        ("falls = [{ start_ms = 29900 }]", "inside the scene"),
        (
            "falls = [{ start_ms = 1000, fall_ms = 0 }]",
            "greater than zero",
        ),
        (
            "falls = [{ start_ms = 1000, low_height_m = 1.75 }]",
            "below height_m",
        ),
        ("falls = [{ start_ms = 1000, shift_m = -0.1 }]", "shift_m"),
        (
            "falls = [{ start_ms = 1000 }]\nrandom_falls = 1",
            "not both",
        ),
        ("random_falls = 3", "do not fit"),
    ];
    for (extra, expected) in cases {
        let reason = error(extra);
        assert!(reason.contains(expected), "{extra}: {reason}");
    }
    let short = scene_text(1, 12_000, "random_falls = 1");
    assert!(matches!(
        Scene::from_toml(&short).unwrap_err(),
        Error::InvalidRoute { reason, .. } if reason.contains("too short")
    ));
}
