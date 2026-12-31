//! One-to-one comparison of estimated and scripted tracks within a capture.

use cc_core::Track;

/// One expected occupant observation, retaining both positions including optional heights.
#[derive(Debug)]
pub struct Observation<'a> {
    /// Scripted occupant at the capture timestamp.
    pub truth: &'a Track,
    /// Absent when no estimate was assigned at this timestamp.
    pub matched: Option<Match<'a>>,
}

/// A horizontal match. Height never influences selection or error.
#[derive(Debug)]
pub struct Match<'a> {
    /// Assigned track, including its original height if available.
    pub estimate: &'a Track,
    /// Estimated X minus scripted X in metres.
    pub dx: f64,
    /// Estimated Y minus scripted Y in metres.
    pub dy: f64,
    /// Euclidean floor distance in metres.
    pub distance: f64,
}

fn candidate<'a>(target: &Track, estimate: &'a Track) -> Option<Match<'a>> {
    if target.timestamp != estimate.timestamp {
        return None;
    }
    let dx = estimate.position.x - target.position.x;
    let dy = estimate.position.y - target.position.y;
    Some(Match {
        estimate,
        dx,
        dy,
        distance: dx.hypot(dy),
    })
}

/// Compare tracks at equal timestamps, returning one row per truth in input order.
/// Greedily take the shortest remaining XY pair, breaking ties by input order.
/// This measures proximity within a frame, not identity across frames.
/// Surplus estimates do not contribute to positional error.
pub fn compare_frame<'a>(truth: &'a [Track], estimates: &'a [Track]) -> Vec<Observation<'a>> {
    // The current mapper emits at most one estimate. Avoid building and sorting pairs.
    if let [target] = truth {
        let matched = estimates
            .iter()
            .filter_map(|e| candidate(target, e))
            .min_by(|a, b| a.distance.total_cmp(&b.distance));
        return vec![Observation {
            truth: target,
            matched,
        }];
    }
    let mut rows = Vec::with_capacity(truth.len());
    let mut pairs = Vec::new();
    for (i, target) in truth.iter().enumerate() {
        rows.push(Observation {
            truth: target,
            matched: None,
        });
        for (j, estimate) in estimates.iter().enumerate() {
            if let Some(pair) = candidate(target, estimate) {
                pairs.push((i, j, pair));
            }
        }
    }
    pairs.sort_by(|a, b| a.2.distance.total_cmp(&b.2.distance));
    let mut used = vec![false; estimates.len()];
    for (i, j, pair) in pairs {
        if !used[j] && rows[i].matched.is_none() {
            rows[i].matched = Some(pair);
            used[j] = true;
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::Position;

    fn track(id: u64, x: f64) -> Track {
        Track {
            id,
            timestamp: 10,
            position: Position { x, y: 0.0, z: None },
        }
    }

    #[test]
    fn signed_offsets_ignore_height_but_preserve_it() {
        let mut truth = [track(1, 4.0)];
        truth[0].position.z = Some(1.0);
        let mut estimates = [track(9, 1.0)];
        estimates[0].position.y = 4.0;
        estimates[0].position.z = Some(2.0);
        let rows = compare_frame(&truth, &estimates);
        let pair = rows[0].matched.as_ref().unwrap();
        assert_eq!((pair.dx, pair.dy, pair.distance), (-3.0, 4.0, 5.0));
        assert_eq!(rows[0].truth.position.z, Some(1.0));
        assert_eq!(pair.estimate.position.z, Some(2.0));
    }

    #[test]
    fn missing_and_stale_estimates_are_not_zero_error() {
        let truth = [track(1, 0.0)];
        let mut stale = track(2, 0.0);
        stale.timestamp -= 1;
        assert!(compare_frame(&truth, &[])[0].matched.is_none());
        assert!(compare_frame(&truth, &[stale])[0].matched.is_none());
        assert!(compare_frame(&[], &truth).is_empty());
    }

    #[test]
    fn closest_occupant_wins_even_when_listed_last() {
        let truth = [track(1, 0.0), track(2, 5.0)];
        let estimates = [track(3, 5.0), track(4, 1.0)];
        let single = compare_frame(&truth, &estimates[..1]);
        assert!(single[0].matched.is_none());
        assert_eq!(single[1].matched.as_ref().unwrap().distance, 0.0);
        let both = compare_frame(&truth, &estimates);
        assert_eq!(both[0].matched.as_ref().unwrap().estimate.id, 4);
        assert_eq!(both[1].matched.as_ref().unwrap().estimate.id, 3);
    }

    #[test]
    fn ties_follow_input_order_and_surplus_estimates_do_not_replace_matches() {
        let truth = [track(1, 0.0), track(2, 2.0)];
        let estimates = [track(3, 1.0), track(4, 1.0), track(5, 9.0)];
        let rows = compare_frame(&truth, &estimates);
        assert_eq!(rows[0].matched.as_ref().unwrap().estimate.id, 3);
        assert_eq!(rows[1].matched.as_ref().unwrap().estimate.id, 4);
    }

    #[test]
    fn single_target_uses_first_nearest_current_estimate() {
        let truth = [track(1, 2.0)];
        let mut estimates = [track(2, 2.0), track(3, 9.0), track(4, 1.0), track(5, 3.0)];
        estimates[0].timestamp -= 1;
        let rows = compare_frame(&truth, &estimates);
        assert_eq!(rows[0].matched.as_ref().unwrap().estimate.id, 4);
    }
}
