use super::*;

const STEP_NS: u64 = 50_000_000; // 50 ms

fn det(positions: Vec<DVec2>) -> Detections {
    Detections {
        positions,
        isolated: Vec::new(),
    }
}

#[test]
fn requires_three_consecutive_hits_before_publishing() {
    let mut tracker = Tracker::default();
    // Hits 1 and 2 stay tentative.
    assert!(
        tracker
            .update(STEP_NS, det(vec![DVec2::new(1.0, 1.0)]))
            .is_empty()
    );
    assert!(
        tracker
            .update(2 * STEP_NS, det(vec![DVec2::new(1.05, 1.0)]))
            .is_empty()
    );
    // Miss on step 3 drops the tentative track.
    assert!(tracker.update(3 * STEP_NS, det(vec![])).is_empty());

    // Now 3 consecutive hits confirm and publish ID 2 (ID 1 was dropped, never recycled).
    assert!(
        tracker
            .update(4 * STEP_NS, det(vec![DVec2::new(1.0, 1.0)]))
            .is_empty()
    );
    assert!(
        tracker
            .update(5 * STEP_NS, det(vec![DVec2::new(1.05, 1.0)]))
            .is_empty()
    );
    let published = tracker.update(6 * STEP_NS, det(vec![DVec2::new(1.10, 1.0)]));
    assert_eq!(published.len(), 1);
    assert_eq!(published[0].id, 2);
    assert_eq!(published[0].last_seen_ns, 6 * STEP_NS);
}

#[test]
fn coasts_confirmed_track_and_expires_after_timeout() {
    let mut tracker = Tracker::default();
    for i in 1..=3_u64 {
        tracker.update(
            i * STEP_NS,
            det(vec![DVec2::new(1.0 + 0.05 * i as f64, 1.0)]),
        );
    }
    let seen_ns = 3 * STEP_NS;

    // Coast for 8 steps (400 ms < 450 ms): still published as a prediction.
    let mut last_x = 1.15;
    for step in 1..=8_u64 {
        let t = seen_ns + step * STEP_NS;
        let estimates = tracker.update(t, det(vec![]));
        assert_eq!(estimates.len(), 1, "step {step}");
        assert_eq!(estimates[0].last_seen_ns, seen_ns);
        assert!(estimates[0].position_m.x > last_x);
        last_x = estimates[0].position_m.x;
    }
    // Step 9 reaches 450 ms == EXPIRE_NS -> track retires.
    assert!(
        tracker
            .update(seen_ns + 9 * STEP_NS, det(vec![]))
            .is_empty()
    );
}

#[test]
fn damps_velocity_while_coasting() {
    let mut tracker = Tracker::default();
    for i in 1..=3_u64 {
        tracker.update(
            i * STEP_NS,
            det(vec![DVec2::new(1.0 + 0.06 * i as f64, 1.0)]),
        );
    }
    let seen_ns = 3 * STEP_NS;
    let first = tracker.update(seen_ns + STEP_NS, det(vec![]));
    let mut prev_speed = first[0].velocity_m_s.length();
    assert!(prev_speed > 0.0);

    for step in 2..=8_u64 {
        let estimates = tracker.update(seen_ns + step * STEP_NS, det(vec![]));
        let speed = estimates[0].velocity_m_s.length();
        assert!(speed < prev_speed, "step {step} should damp speed");
        prev_speed = speed;
    }
}

#[test]
fn accepts_isolated_detection_only_for_unmatched_confirmed_track() {
    let mut tracker = Tracker::default();
    // Isolated detection alone never starts a new track.
    for i in 1..=4_u64 {
        let res = tracker.update(
            i * STEP_NS,
            Detections {
                positions: Vec::new(),
                isolated: vec![DVec2::new(2.0, 2.0)],
            },
        );
        assert!(res.is_empty());
    }

    // Confirm a track with full detections, then correct it via an isolated vote within 30 cm.
    for i in 5..=7_u64 {
        tracker.update(i * STEP_NS, det(vec![DVec2::new(2.0, 2.0)]));
    }
    let corrected = tracker.update(
        8 * STEP_NS,
        Detections {
            positions: Vec::new(),
            isolated: vec![DVec2::new(2.1, 2.0)],
        },
    );
    assert_eq!(corrected.len(), 1);
    assert_eq!(corrected[0].last_seen_ns, 8 * STEP_NS);
}

#[test]
fn never_recycles_retired_track_ids() {
    let mut tracker = Tracker::default();
    for i in 1..=3_u64 {
        tracker.update(i * STEP_NS, det(vec![DVec2::new(1.0, 1.0)]));
    }
    // Expire track 1.
    tracker.update(3 * STEP_NS + EXPIRE_NS, det(vec![]));
    // Confirm a new track at the same spot -> must get ID 2.
    let mut last = Vec::new();
    for i in 1..=3_u64 {
        last = tracker.update(
            3 * STEP_NS + EXPIRE_NS + i * STEP_NS,
            det(vec![DVec2::new(1.0, 1.0)]),
        );
    }
    assert_eq!(last.len(), 1);
    assert_eq!(last[0].id, 2);
}
