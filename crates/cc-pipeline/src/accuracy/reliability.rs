//! Observation-weighted coverage and per-occupant gaps for fixed-rate simulation.

use super::Observation;
use std::collections::HashMap;

/// Accumulates complete frames in capture order, including empty frames.
#[derive(Default)]
pub struct Reliability {
    expected: usize,
    matched: usize,
    warmup_missing: usize,
    gaps: HashMap<u64, usize>,
    next_gaps: HashMap<u64, usize>,
    longest: usize,
}

impl Reliability {
    /// Record one frame. Warm-up misses count toward loss but never extend a dropout.
    pub fn record(&mut self, rows: &[Observation<'_>], warming_up: bool) {
        self.expected += rows.len();
        self.next_gaps.clear();
        for row in rows {
            if row.matched.is_some() {
                self.matched += 1;
            } else if warming_up {
                self.warmup_missing += 1;
            } else {
                let id = row.truth.id;
                let length = self.gaps.get(&id).copied().unwrap_or(0) + 1;
                self.next_gaps.insert(id, length);
                self.longest = self.longest.max(length);
            }
        }
        // A match or an occupant leaving the scene ends their gap.
        std::mem::swap(&mut self.gaps, &mut self.next_gaps);
    }

    /// Summarise a run with at least one expected occupant observation.
    pub fn summary(&self) -> Option<Coverage> {
        if self.expected == 0 {
            return None;
        }
        let missing = self.expected - self.matched;
        Some(Coverage {
            expected: self.expected,
            matched: self.matched,
            missing,
            coverage_pct: 100.0 * self.matched as f64 / self.expected as f64,
            loss_pct: 100.0 * missing as f64 / self.expected as f64,
            warmup_missing: self.warmup_missing,
            longest_dropout_frames: self.longest,
        })
    }
}

/// Whole-run counts and percentages, with one opportunity per occupant per capture.
#[derive(Debug)]
pub struct Coverage {
    /// Scripted occupant observations, including warm-up.
    pub expected: usize,
    /// Observations assigned an estimate regardless of its distance.
    pub matched: usize,
    /// Observations without an estimate.
    pub missing: usize,
    /// Percentage of expected observations matched.
    pub coverage_pct: f64,
    /// Percentage of expected observations missed.
    pub loss_pct: f64,
    /// Missing observations during initial DSP warm-up.
    pub warmup_missing: usize,
    /// Longest consecutive post-warm-up absence of an estimate for one occupant.
    pub longest_dropout_frames: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accuracy::compare_frame;
    use cc_core::{Position, Track};

    fn track(id: u64) -> Track {
        Track {
            id,
            timestamp: 0,
            position: Position {
                x: id as f64,
                y: 0.0,
                z: None,
            },
        }
    }

    #[test]
    fn empty_and_fully_tracked() {
        let mut run = Reliability::default();
        assert!(run.summary().is_none());
        let truth = [track(1)];
        run.record(&compare_frame(&truth, &truth), false);
        let s = run.summary().unwrap();
        assert_eq!(
            (s.coverage_pct, s.loss_pct, s.longest_dropout_frames),
            (100., 0., 0)
        );
    }

    #[test]
    fn never_detected_counts_after_warmup_even_without_recovery() {
        let mut run = Reliability::default();
        for i in 0..5 {
            run.record(&compare_frame(&[track(1)], &[]), i < 2);
        }
        let s = run.summary().unwrap();
        assert_eq!((s.expected, s.matched, s.missing), (5, 0, 5));
        assert_eq!((s.coverage_pct, s.loss_pct), (0., 100.));
        assert_eq!((s.warmup_missing, s.longest_dropout_frames), (2, 3));
    }

    #[test]
    fn gaps_follow_individuals_and_end_on_recovery_or_departure() {
        let mut run = Reliability::default();
        let truth = [track(1), track(2)];
        for detected in [1, 1, 2, 1] {
            run.record(&compare_frame(&truth, &[track(detected)]), false);
        }
        run.record(&[], false);
        run.record(&compare_frame(&truth, &[]), false);
        run.record(&compare_frame(&truth, &[]), false);
        let s = run.summary().unwrap();
        assert_eq!((s.expected, s.matched, s.missing), (12, 4, 8));
        assert_eq!(s.longest_dropout_frames, 2);
        assert!((s.coverage_pct - 100. / 3.).abs() < 1e-10);
        assert!((s.loss_pct - 200. / 3.).abs() < 1e-10);
    }
}
