//! Aggregate a simulated run independently of its output format.

use super::{
    Coverage, ErrorStatistics, ErrorSummary, Observation, Reliability, StatisticsError,
    statistics::validate,
};

/// Inclusive horizontal distance limits in metres.
pub const DEFAULT_THRESHOLDS: &[f64] = &[0.25, 0.5, 0.75, 1.0, 1.5, 2.0];

/// Matched distances and per-occupant reliability for a single run.
#[derive(Default)]
pub struct Evaluation {
    errors: Vec<f64>,
    reliability: Reliability,
    dx: f64,
    dy: f64,
}

/// Results for one inclusive distance limit. Undefined percentages are absent.
#[derive(Debug)]
pub struct ThresholdResult {
    /// Horizontal distance in metres.
    pub limit_m: f64,
    /// Number of estimates within the limit.
    pub within: usize,
    /// Percentage among matched observations.
    pub matched_pct: Option<f64>,
    /// Percentage among all expected observations, including misses.
    pub overall_pct: Option<f64>,
}

/// Reusable summary with no wall-clock timing or combined score.
#[derive(Debug)]
pub struct EvaluationReport {
    /// Absent for a scene with no expected observations.
    pub coverage: Option<Coverage>,
    /// Matched horizontal distances, absent if no estimates matched.
    pub horizontal: Option<ErrorSummary>,
    /// Mean signed X and Y errors in metres.
    pub bias_m: Option<(f64, f64)>,
    /// Results in the requested order.
    pub thresholds: Vec<ThresholdResult>,
}

impl Evaluation {
    /// Record the complete comparison for one capture, including empty frames.
    pub fn record(&mut self, rows: &[Observation<'_>], warmup: bool) {
        self.reliability.record(rows, warmup);
        for pair in rows.iter().filter_map(|row| row.matched.as_ref()) {
            self.errors.push(pair.distance);
            self.dx += pair.dx;
            self.dy += pair.dy;
        }
    }

    /// Finalise the report, rejecting non-finite or negative errors and limits.
    pub fn finish(self, limits: &[f64]) -> Result<EvaluationReport, StatisticsError> {
        let coverage = self.reliability.summary();
        let horizontal = match ErrorStatistics::new(self.errors) {
            Ok(stats) => Some(stats),
            Err(StatisticsError::Empty) => None,
            Err(error) => return Err(error),
        };
        let bias_m = horizontal.as_ref().map(|stats| {
            let n = stats.count() as f64;
            (self.dx / n, self.dy / n)
        });
        let mut thresholds = Vec::new();
        for &limit_m in limits {
            validate(limit_m)?;
            let within = horizontal
                .as_ref()
                .map(|s| s.count_within(limit_m))
                .transpose()?
                .unwrap_or(0);
            let percentage = |n: usize| 100.0 * within as f64 / n as f64;
            thresholds.push(ThresholdResult {
                limit_m,
                within,
                matched_pct: horizontal.as_ref().map(|s| percentage(s.count())),
                overall_pct: coverage.as_ref().map(|c| percentage(c.expected)),
            });
        }
        Ok(EvaluationReport {
            coverage,
            horizontal: horizontal.as_ref().map(ErrorStatistics::summary),
            bias_m,
            thresholds,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accuracy::compare_frame;
    use cc_core::{Position, Track};

    #[test]
    fn limits_include_boundary_and_misses_only_affect_overall_rate() {
        let truth = [Track {
            id: 1,
            timestamp: 0,
            position: Position {
                x: 0.,
                y: 0.,
                z: None,
            },
        }];
        let mut estimate = truth.clone();
        let mut run = Evaluation::default();
        for x in [0.25, -0.75] {
            estimate[0].position.x = x;
            run.record(&compare_frame(&truth, &estimate), false);
        }
        run.record(&compare_frame(&truth, &[]), false);
        let report = run.finish(&[0.25, 0.5, 0.75]).unwrap();
        let stats = report.horizontal.unwrap();
        assert_eq!(
            (stats.count, stats.mean_m, stats.median_m, stats.sd_m),
            (2, 0.5, 0.5, 0.25)
        );
        assert_eq!((stats.p95_m, stats.max_m), (0.75, 0.75));
        assert_eq!(stats.rmse_m, 0.3125_f64.sqrt());
        assert_eq!(report.bias_m, Some((-0.25, 0.)));
        assert_eq!(report.thresholds[0].matched_pct, Some(50.));
        assert_eq!(report.thresholds[1].overall_pct, Some(100. / 3.));
        assert_eq!(report.thresholds[2].within, 2);
        assert_eq!(report.thresholds[2].matched_pct, Some(100.));
    }

    #[test]
    fn no_occupants_has_no_denominators() {
        let report = Evaluation::default().finish(DEFAULT_THRESHOLDS).unwrap();
        assert!(report.coverage.is_none() && report.horizontal.is_none());
        assert!(
            report
                .thresholds
                .iter()
                .all(|r| r.matched_pct.is_none() && r.overall_pct.is_none())
        );
        assert!(Evaluation::default().finish(&[f64::NAN]).is_err());
    }
}
