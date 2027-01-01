use super::*;
use crate::{SpaceConfig, VoxelGrid, build_planar_occupancy_frame};
use glam::DVec2;

#[test]
fn track_frame_marks_predicted_tracks_and_excludes_them_from_occupancy_and_alerts() {
    let now = 200_000_000;
    let frame = TrackFrame::new(
        now,
        vec![
            Estimate {
                id: 1,
                position_m: DVec2::new(1.2, 2.3),
                velocity_m_s: DVec2::new(0.5, 0.0),
                last_seen_ns: now,
            },
            Estimate {
                id: 2,
                position_m: DVec2::new(3.4, 1.5),
                velocity_m_s: DVec2::new(0.0, -0.4),
                last_seen_ns: now - 50_000_000,
            },
        ],
    );

    assert_eq!(frame.tracks.len(), 2);
    assert!(frame.tracks.iter().all(|t| t.position.z.is_none()));
    assert!(!frame.motion[&1].predicted);
    assert!(frame.motion[&2].predicted);

    let space =
        SpaceConfig::from_toml(include_str!("../../../../config/space.example.toml")).unwrap();
    let grid = VoxelGrid::new(&space).unwrap();
    let occupancy = frame.occupancy(|pts, t| build_planar_occupancy_frame(&grid, pts, t));
    assert_eq!(occupancy.timestamp, now);
    assert_eq!(occupancy.centroids.len(), 1);
    assert!((occupancy.centroids[0].x - 1.2).abs() < 1e-12);

    let diagnostics = Diagnostics {
        motion: frame.motion.clone(),
        echo_counts: vec![Some(1), Some(1)],
        matches: Vec::new(),
    };
    let measured = diagnostics.measured(&frame.tracks);
    assert_eq!(measured.len(), 1);
    assert_eq!(measured[0].id, 1);
    assert_eq!(diagnostics.mean_error_m(), None);
}

#[test]
fn errors_matches_truth_once_per_id_within_two_metre_gate() {
    let now = 100_000_000;
    let frame = TrackFrame::new(
        now,
        vec![
            Estimate {
                id: 10,
                position_m: DVec2::new(1.1, 1.0),
                velocity_m_s: DVec2::ZERO,
                last_seen_ns: now,
            },
            Estimate {
                id: 11,
                position_m: DVec2::new(4.9, 3.9),
                velocity_m_s: DVec2::ZERO,
                last_seen_ns: now,
            },
        ],
    );
    let truth = vec![Track {
        id: 1,
        position: Position {
            x: 1.0,
            y: 1.0,
            z: Some(0.85),
        },
        timestamp: now,
    }];
    let matches = frame.errors(&truth);
    assert_eq!(matches.len(), 1);
    assert_eq!((matches[0].0, matches[0].1), (1, 10));
    assert!((matches[0].2 - 0.1).abs() < 1e-12);
}
