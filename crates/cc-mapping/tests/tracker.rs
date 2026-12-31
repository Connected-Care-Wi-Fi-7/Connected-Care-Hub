//! The tracker on scripted detections.

use cc_core::{Position, Track};
use cc_mapping::{Tracker, TrackerConfig, TrackerError};

const MS: u64 = 1_000_000;

fn at(x: f64, y: f64) -> Position {
    Position { x, y, z: None }
}

fn tracker() -> Tracker {
    Tracker::new(TrackerConfig {
        gate_m: 0.5,
        max_gap_ms: 1_000,
    })
    .unwrap()
}

fn ids(tracks: &[Track]) -> Vec<u64> {
    tracks.iter().map(|track| track.id).collect()
}

#[test]
fn a_walking_detection_keeps_its_id() {
    let mut tracker = tracker();
    for step in 0..100 {
        let tracks = tracker.update(step * 5 * MS, &[at(1.0 + step as f64 * 0.01, 2.0)]);
        assert_eq!(ids(&tracks), [1], "step {step}");
        assert_eq!(tracks[0].timestamp, step * 5 * MS);
    }
}

#[test]
fn two_tracks_keep_their_ids_whatever_the_detection_order() {
    let mut tracker = tracker();
    assert_eq!(
        ids(&tracker.update(0, &[at(1.0, 1.0), at(3.0, 1.5)])),
        [1, 2]
    );
    for step in 1..50 {
        let shift = step as f64 * 0.02;
        // The mapper gives no order, so swap the detections every frame.
        let mut detections = vec![at(1.0 + shift, 1.0), at(3.0 - shift, 1.5)];
        if step % 2 == 1 {
            detections.reverse();
        }
        let tracks = tracker.update(step * 5 * MS, &detections);
        assert_eq!(ids(&tracks), [1, 2]);
        assert!((tracks[0].position.x - (1.0 + shift)).abs() < 1e-12);
        assert!((tracks[1].position.x - (3.0 - shift)).abs() < 1e-12);
    }
}

#[test]
fn a_brief_missed_detection_holds_the_last_position_and_id() {
    let mut tracker = tracker();
    tracker.update(0, &[at(1.0, 1.0)]);
    let held = tracker.update(500 * MS, &[]);
    assert_eq!(ids(&held), [1]);
    assert_eq!(held[0].timestamp, 0, "the time of the last measurement");
    assert!((held[0].position.x - 1.0).abs() < 1e-12);
    let tracks = tracker.update(1_000 * MS, &[at(1.2, 1.0)]);
    assert_eq!(ids(&tracks), [1]);
    assert_eq!(tracks[0].timestamp, 1_000 * MS);
}

#[test]
fn a_track_expires_after_the_gap_and_its_id_is_not_reused() {
    let mut tracker = tracker();
    tracker.update(0, &[at(1.0, 1.0)]);
    assert_eq!(ids(&tracker.update(1_000 * MS, &[])), [1], "held for 1 s");
    assert!(tracker.update(1_001 * MS, &[]).is_empty(), "expired");
    assert_eq!(ids(&tracker.update(1_002 * MS, &[at(1.0, 1.0)])), [2]);
}

#[test]
fn a_detection_outside_the_gate_starts_a_new_track() {
    let mut tracker = tracker();
    tracker.update(0, &[at(1.0, 1.0)]);
    let tracks = tracker.update(5 * MS, &[at(1.6, 1.0)]);
    assert_eq!(ids(&tracks), [1, 2]);
    assert_eq!(tracks[0].timestamp, 0, "track 1 is held");
    assert_eq!(tracks[1].timestamp, 5 * MS);
    // The gate is inclusive.
    let tracks = tracker.update(10 * MS, &[at(1.6, 1.5)]);
    assert_eq!(tracks[1].timestamp, 10 * MS);
}

#[test]
fn the_closest_pair_wins_when_two_detections_share_a_track() {
    let mut tracker = tracker();
    tracker.update(0, &[at(1.0, 1.0)]);
    let tracks = tracker.update(5 * MS, &[at(1.3, 1.0), at(1.1, 1.0)]);
    assert_eq!(ids(&tracks), [1, 2]);
    assert!((tracks[0].position.x - 1.1).abs() < 1e-12);
    assert!((tracks[1].position.x - 1.3).abs() < 1e-12);
}

#[test]
fn height_is_carried_but_not_matched_on() {
    let mut tracker = tracker();
    tracker.update(
        0,
        &[Position {
            z: Some(1.7),
            ..at(1.0, 1.0)
        }],
    );
    let tracks = tracker.update(
        5 * MS,
        &[Position {
            z: Some(0.2),
            ..at(1.0, 1.0)
        }],
    );
    assert_eq!(ids(&tracks), [1]);
    assert_eq!(tracks[0].position.z, Some(0.2));
}

#[test]
fn non_finite_detections_are_ignored() {
    let mut tracker = tracker();
    assert!(tracker.update(0, &[at(f64::NAN, 1.0)]).is_empty());
    assert_eq!(ids(&tracker.update(5 * MS, &[at(1.0, 1.0)])), [1]);
}

#[test]
fn the_gate_must_be_positive_and_finite() {
    for gate_m in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let config = TrackerConfig {
            gate_m,
            ..TrackerConfig::default()
        };
        assert!(matches!(Tracker::new(config), Err(TrackerError::Gate(_))));
    }
}

#[test]
fn an_empty_table_takes_the_defaults() {
    let config: TrackerConfig = toml::from_str("").unwrap();
    assert_eq!(config, TrackerConfig::default());
    assert!(toml::from_str::<TrackerConfig>("speed = 1").is_err());
}
