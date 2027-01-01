use std::path::Path;

use cc_core::{CsiPoll, CsiSource};
use cc_sim::{OccupantSample, Scene, SimulatedSource};

fn load_scene(file: &str) -> Scene {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scenes")
        .join(file);
    Scene::load(path).unwrap()
}

fn single_pose_at(scene: &Scene, time_ns: u64) -> OccupantSample {
    let mut samples = scene.sample_at_ns(time_ns).unwrap();
    let pose = samples.next().unwrap();
    assert!(samples.next().is_none());
    pose
}

#[test]
fn walk_changes_horizontal_direction_at_standing_height() {
    let scene = load_scene("walk.toml");
    for (time_ns, position) in [
        (0, (0.5, 1.0)),
        (1_500_000_000, (2.0, 1.0)),
        (3_500_000_000, (3.5, 1.5)),
        (scene.duration_ns(), (3.5, 2.0)),
    ] {
        let pose = single_pose_at(&scene, time_ns);
        assert_eq!((pose.x_m, pose.y_m), position);
        assert_eq!(pose.height_m, 1.75);
    }
}

#[test]
fn sit_lowers_gradually_and_holds_seated_height() {
    let scene = load_scene("sit.toml");
    for (time_ns, height_m) in [
        (1_000_000_000, 1.75),
        (1_500_000_000, 1.375),
        (2_000_000_000, 1.0),
        (scene.duration_ns(), 1.0),
    ] {
        let pose = single_pose_at(&scene, time_ns);
        assert_eq!((pose.x_m, pose.y_m, pose.height_m), (2.0, 1.5, height_m));
    }
}

#[test]
fn fall_reaches_a_lower_height_in_a_quarter_second() {
    let scene = load_scene("fall.toml");
    for (time_ns, x_m, height_m) in [
        (1_000_000_000, 2.0, 1.75),
        (1_125_000_000, 2.25, 1.0),
        (1_250_000_000, 2.5, 0.25),
        (scene.duration_ns(), 2.5, 0.25),
    ] {
        let pose = single_pose_at(&scene, time_ns);
        assert_eq!((pose.x_m, pose.y_m, pose.height_m), (x_m, 1.5, height_m));
    }
}

#[test]
fn two_occupants_move_simultaneously_along_distinct_paths() {
    let scene = load_scene("two-occupants.toml");
    let at = |time_ns| {
        scene
            .sample_at_ns(time_ns)
            .unwrap()
            .map(|pose| (pose.id, pose.x_m, pose.y_m, pose.height_m))
            .collect::<Vec<_>>()
    };
    assert_eq!(at(1_000_000_000), [(1, 1.5, 1.0, 1.75), (2, 3.5, 3.5, 1.5)]);
    assert_eq!(at(2_000_000_000), [(1, 2.5, 1.0, 1.75), (2, 3.5, 3.0, 1.5)]);
    assert_eq!(
        at(scene.duration_ns()),
        [(1, 4.5, 1.0, 1.75), (2, 3.5, 2.0, 1.5)]
    );
}

fn moves_between(scene: &Scene, id: u64, from_ms: u64, to_ms: u64) -> bool {
    let at = |time_ms: u64| {
        scene
            .sample_at_ns(time_ms * 1_000_000)
            .unwrap()
            .find(|pose| pose.id == id)
            .map(|pose| {
                (
                    pose.x_m.to_bits(),
                    pose.y_m.to_bits(),
                    pose.height_m.to_bits(),
                )
            })
            .unwrap()
    };
    (from_ms..=to_ms)
        .step_by(50)
        .any(|time_ms| at(time_ms) != at(from_ms))
}

#[test]
fn random_walk_keeps_moving() {
    let scene = load_scene("random-walk.toml");
    assert_eq!(scene.duration_ms(), 60_000);
    for second in 1..60 {
        let from = second * 1_000;
        assert!(
            moves_between(&scene, 1, from, from + 1_000),
            "still at {second} s"
        );
    }
}

#[test]
fn random_walk_falls_twice_and_gets_up() {
    let scene = load_scene("random-walk-falls.toml");
    assert_eq!(scene.duration_ms(), 90_000);
    assert!(load_scene("random-walk.toml").falls().is_empty());
    let falls = scene.falls();
    assert_eq!(falls.len(), 2);
    let height = |time_ms| {
        let frames = &scene.occupants()[0].keyframes;
        frames
            .iter()
            .find(|k| k.time_ms == time_ms)
            .unwrap()
            .height_m
    };
    for fall in falls {
        assert_eq!(fall.occupant_id, 1);
        assert_eq!(fall.landed_ms - fall.start_ms, 250);
        assert_eq!(height(fall.start_ms), 1.75);
        assert_eq!(height(fall.landed_ms), 0.25);
        // Down for 5 s, then up over 2 s and walking again.
        assert_eq!(height(fall.landed_ms + 7_000), 1.75);
        let walking = fall.landed_ms + 8_000;
        assert!(moves_between(&scene, 1, walking, walking + 1_000));
    }
}

#[test]
fn walk_stop_walk_stands_still_for_thirty_seconds() {
    let scene = load_scene("walk-stop-walk.toml");
    assert!(moves_between(&scene, 1, 1_000, 14_000));
    assert!(!moves_between(&scene, 1, 15_000, 45_000));
    assert!(moves_between(&scene, 1, 46_000, 60_000));
}

#[test]
fn one_occupant_stays_still_while_the_other_walks() {
    let scene = load_scene("one-still-one-walking.toml");
    assert!(!moves_between(&scene, 1, 0, 60_000));
    for second in 1..60 {
        let from = second * 1_000;
        assert!(
            moves_between(&scene, 2, from, from + 1_000),
            "still at {second} s"
        );
    }
}

#[derive(Debug, PartialEq, Eq)]
struct FrameSnapshot {
    timestamp_ns: u64,
    coefficient_bits: Vec<(u64, u64)>,
}

fn read_stream(file: &str, source: &mut dyn CsiSource, frame_count: usize) -> Vec<FrameSnapshot> {
    let layout = source.session().layout.clone();
    let mut snapshots = Vec::with_capacity(frame_count);
    for index in 0..frame_count {
        let CsiPoll::Frame(frame) = source.poll_frame().unwrap() else {
            panic!("{file}: expected CSI frame {index}");
        };
        assert!(
            frame.csi.validate_for(&layout).is_ok(),
            "{file}: invalid layout at frame {index}"
        );

        let mut coefficient_bits = Vec::new();
        for tx in 0..layout.tx_count {
            for rx in 0..layout.rx_count {
                for tone in 0..layout.subcarrier_indices.len() {
                    let coefficient = frame
                        .csi
                        .get(&layout, tx, rx, tone)
                        .unwrap()
                        .as_ref()
                        .unwrap();
                    assert!(
                        coefficient.real.is_finite() && coefficient.imaginary.is_finite(),
                        "{file}: non-finite coefficient at frame {index}, [{tx}, {rx}, {tone}]"
                    );
                    coefficient_bits
                        .push((coefficient.real.to_bits(), coefficient.imaginary.to_bits()));
                }
            }
        }
        snapshots.push(FrameSnapshot {
            timestamp_ns: frame.captured_at_ns,
            coefficient_bits,
        });
    }
    assert!(
        matches!(source.poll_frame().unwrap(), CsiPoll::EndOfStream),
        "{file}: expected end after {frame_count} frames"
    );
    snapshots
}

#[test]
fn fixed_seed_reproduces_every_frame_for_all_example_scenes() {
    const FRAME_RATE_HZ: u64 = 30;
    const SEED: u64 = 42;

    for (file, frame_count) in [
        ("walk.toml", 120),
        ("sit.toml", 90),
        ("fall.toml", 90),
        ("two-occupants.toml", 120),
        ("random-walk.toml", 1800),
        ("random-walk-falls.toml", 2700),
        ("walk-stop-walk.toml", 1800),
        ("one-still-one-walking.toml", 1800),
    ] {
        let mut first = SimulatedSource::new(load_scene(file), FRAME_RATE_HZ, SEED).unwrap();
        let mut second = SimulatedSource::new(load_scene(file), FRAME_RATE_HZ, SEED).unwrap();
        let first_stream = read_stream(file, &mut first, frame_count);
        let second_stream = read_stream(file, &mut second, frame_count);
        for (index, (expected, actual)) in first_stream.iter().zip(&second_stream).enumerate() {
            assert_eq!(actual, expected, "{file}: stream mismatch at frame {index}");
        }
    }
}

fn scene_text(file: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scenes")
        .join(file);
    std::fs::read_to_string(path).unwrap()
}

fn positions(scene: &Scene) -> Vec<(f64, f64)> {
    scene
        .occupants()
        .iter()
        .flat_map(|o| &o.keyframes)
        .map(|k| (k.x_m, k.y_m))
        .collect()
}

#[test]
fn route_seed_reports_the_file_seed_or_none() {
    assert_eq!(load_scene("random-walk.toml").route_seed(), Some(1));
    assert_eq!(
        load_scene("one-still-one-walking.toml").route_seed(),
        Some(3)
    );
    assert_eq!(load_scene("walk.toml").route_seed(), None);
}

#[test]
fn a_replacement_route_seed_changes_the_walk_repeatably() {
    let text = scene_text("random-walk.toml");
    let file = Scene::from_toml(&text).unwrap();
    let same = Scene::from_toml_with_route_seed(&text, 1).unwrap();
    assert_eq!(positions(&same), positions(&file));

    let other = Scene::from_toml_with_route_seed(&text, 12_345).unwrap();
    assert_eq!(other.route_seed(), Some(12_345));
    assert_ne!(positions(&other), positions(&file));
    let again = Scene::from_toml_with_route_seed(&text, 12_345).unwrap();
    assert_eq!(positions(&again), positions(&other));
}

#[test]
fn a_replacement_route_seed_leaves_keyframe_occupants_alone() {
    let text = scene_text("one-still-one-walking.toml");
    let file = Scene::from_toml(&text).unwrap();
    let other = Scene::from_toml_with_route_seed(&text, 99).unwrap();
    assert_eq!(positions_of(&other, 1), positions_of(&file, 1));
    assert_ne!(positions_of(&other, 2), positions_of(&file, 2));
    let walk = scene_text("walk.toml");
    let walk_file = Scene::from_toml(&walk).unwrap();
    let walk_seeded = Scene::from_toml_with_route_seed(&walk, 99).unwrap();
    assert_eq!(walk_seeded.route_seed(), None);
    assert_eq!(positions(&walk_seeded), positions(&walk_file));
}

fn positions_of(scene: &Scene, id: u64) -> Vec<(f64, f64)> {
    scene
        .occupants()
        .iter()
        .filter(|o| o.id == id)
        .flat_map(|o| &o.keyframes)
        .map(|k| (k.x_m, k.y_m))
        .collect()
}
