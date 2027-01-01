//! Simulator-only comparisons at window midpoints.

use std::{collections::BTreeMap, fmt};

use super::Diagnostics;

/// Counts missed people independently of the error on successful matches.
#[derive(Default)]
pub struct Score {
    expected: usize,
    extra: usize,
    switches: usize,
    predicted: usize,
    last_id: BTreeMap<u64, u64>,
    errors: Vec<f64>,
}

impl Score {
    /// Count the scripted occupants once each, including the confirmation period.
    pub fn record(&mut self, window: &Diagnostics, occupants: usize) {
        self.expected += occupants;
        self.extra += window.motion.len() - window.matches.len();
        self.predicted += window.motion.values().filter(|m| m.predicted).count();
        for &(person, track, error) in &window.matches {
            self.errors.push(error);
            if self
                .last_id
                .insert(person, track)
                .is_some_and(|old| old != track)
            {
                self.switches += 1;
            }
        }
    }
}

impl fmt::Display for Score {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let matched = self.errors.len();
        let missed = self.expected - matched;
        let close = self.errors.iter().filter(|&&error| error <= 0.35).count();
        writeln!(
            f,
            "Within 35 cm: {close}/{} positions, {matched} matched, {missed} missed, {} extra",
            self.expected, self.extra
        )?;
        writeln!(
            f,
            "ID switches: {}, predicted positions: {}",
            self.switches, self.predicted
        )?;
        if !self.errors.is_empty() {
            let mut sorted = self.errors.clone();
            sorted.sort_by(f64::total_cmp);
            let quantile = |fraction: f64| {
                let index = fraction * (matched - 1) as f64;
                let low = sorted[index.floor() as usize];
                low + (sorted[index.ceil() as usize] - low) * index.fract()
            };
            writeln!(
                f,
                "Matched floor error: median {:.4} m, p95 {:.4} m",
                quantile(0.5),
                quantile(0.95)
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Motion;

    fn motion(predicted: bool) -> Motion {
        Motion {
            velocity_m_s: [0.0, 0.0],
            last_seen_ns: 0,
            predicted,
        }
    }

    #[test]
    fn score_counts_matches_misses_extras_and_id_switches() {
        let mut score = Score::default();

        // Window 1: 2 expected, person 1 matched to track 1 (0.10 m), person 2 missed, 1 extra track (predicted).
        let w1 = Diagnostics {
            motion: BTreeMap::from([(1, motion(false)), (99, motion(true))]),
            echo_counts: vec![Some(2), Some(2)],
            matches: vec![(1, 1, 0.10)],
        };
        score.record(&w1, 2);

        // Window 2: person 1 switches to track 2 (0.50 m > 0.35 m), person 2 matched to track 3 (0.20 m).
        let w2 = Diagnostics {
            motion: BTreeMap::from([(2, motion(false)), (3, motion(false))]),
            echo_counts: vec![Some(2), Some(2)],
            matches: vec![(1, 2, 0.50), (2, 3, 0.20)],
        };
        score.record(&w2, 2);

        let text = score.to_string();
        assert!(
            text.contains("Within 35 cm: 2/4 positions, 3 matched, 1 missed, 1 extra"),
            "{text}"
        );
        assert!(
            text.contains("ID switches: 1, predicted positions: 1"),
            "{text}"
        );
        assert!(text.contains("median 0.2000 m"), "{text}");
    }
}
