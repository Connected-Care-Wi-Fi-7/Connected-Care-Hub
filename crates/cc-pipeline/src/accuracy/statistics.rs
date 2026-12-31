/// Invalid input to a localisation statistic.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum StatisticsError {
    /// No matched positions were available.
    #[error("at least one matched position is required")]
    Empty,
    /// Distances and thresholds must be finite and non-negative.
    #[error("invalid distance in metres: {0}")]
    InvalidDistance(f64),
}

/// A non-empty set of matched errors, sorted once for rank and threshold queries.
#[derive(Debug)]
pub struct ErrorStatistics {
    sorted: Vec<f64>,
}

pub(super) fn validate(distance: f64) -> Result<(), StatisticsError> {
    if distance.is_finite() && distance >= 0.0 {
        Ok(())
    } else {
        Err(StatisticsError::InvalidDistance(distance))
    }
}

/// Final statistics in metres. No raw samples are retained.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ErrorSummary {
    /// Number of matched observations.
    pub count: usize,
    /// Mean horizontal error.
    pub mean_m: f64,
    /// Median horizontal error.
    pub median_m: f64,
    /// Population standard deviation.
    pub sd_m: f64,
    /// Root mean square error.
    pub rmse_m: f64,
    /// Nearest-rank 95th percentile.
    pub p95_m: f64,
    /// Largest horizontal error.
    pub max_m: f64,
}

impl ErrorStatistics {
    /// Calculate the shared terminal and export statistics once.
    pub fn summary(&self) -> ErrorSummary {
        let mean_m = self.mean();
        ErrorSummary {
            count: self.count(),
            mean_m,
            median_m: self.median(),
            sd_m: self.rms_about(mean_m),
            rmse_m: self.rmse(),
            p95_m: self.p95(),
            max_m: self.max_error(),
        }
    }

    /// Consume the samples, rejecting empty input or any invalid distance.
    pub fn new(mut errors: Vec<f64>) -> Result<Self, StatisticsError> {
        if errors.is_empty() {
            return Err(StatisticsError::Empty);
        }
        errors.iter().copied().try_for_each(validate)?;
        errors.sort_unstable_by(f64::total_cmp);
        Ok(Self { sorted: errors })
    }

    /// Number of matched observations.
    pub fn count(&self) -> usize {
        self.sorted.len()
    }

    /// Arithmetic mean of the distances in metres.
    pub fn mean(&self) -> f64 {
        self.sorted.iter().sum::<f64>() / self.count() as f64
    }

    /// Middle distance in metres, averaging the two central values for even counts.
    pub fn median(&self) -> f64 {
        let n = self.count();
        self.sorted[(n - 1) / 2].midpoint(self.sorted[n / 2])
    }

    /// Population standard deviation in metres across the complete set of matches.
    pub fn standard_deviation(&self) -> f64 {
        self.rms_about(self.mean())
    }

    /// Root mean square error in metres.
    pub fn rmse(&self) -> f64 {
        self.rms_about(0.0)
    }

    fn rms_about(&self, centre: f64) -> f64 {
        let sum = self
            .sorted
            .iter()
            .map(|x| (x - centre).powi(2))
            .sum::<f64>();
        (sum / self.count() as f64).sqrt()
    }

    /// Nearest-rank 95th percentile in metres, at rank ceil(0.95 × count).
    pub fn p95(&self) -> f64 {
        let n = self.count();
        // ceil(0.95 * n) - 1 = n - floor(n / 20) - 1.
        self.sorted[n - n / 20 - 1]
    }

    /// Largest observed error in metres.
    pub fn max_error(&self) -> f64 {
        self.sorted[self.count() - 1]
    }

    /// Number of matched errors at or below the distance limit in metres.
    pub fn count_within(&self, limit_m: f64) -> Result<usize, StatisticsError> {
        validate(limit_m)?;
        Ok(self.sorted.partition_point(|&error| error <= limit_m))
    }

    /// Percentage (0 to 100) of matched errors at or below the distance limit.
    pub fn percentage_within(&self, limit_m: f64) -> Result<f64, StatisticsError> {
        Ok(100.0 * self.count_within(limit_m)? as f64 / self.count() as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsorted_distances_and_inclusive_thresholds() {
        let stats = ErrorStatistics::new(vec![4.0, 1.0, 0.0, 1.0, 2.0]).unwrap();
        assert_eq!(stats.count(), 5);
        assert_eq!(stats.mean(), 1.6);
        assert_eq!(stats.median(), 1.0);
        assert!((stats.standard_deviation() - 1.84_f64.sqrt()).abs() < 1e-12);
        assert!((stats.rmse() - 4.4_f64.sqrt()).abs() < 1e-12);
        assert_eq!(stats.count_within(1.0), Ok(3));
        assert_eq!(stats.percentage_within(1.0), Ok(60.0));
        assert_eq!(stats.percentage_within(0.0), Ok(20.0));
    }

    #[test]
    fn nearest_rank_excludes_one_outlier_in_twenty() {
        let stats = ErrorStatistics::new((1..=20).rev().map(f64::from).collect()).unwrap();
        assert_eq!(stats.median(), 10.5);
        assert_eq!(stats.p95(), 19.0);
        assert_eq!(stats.max_error(), 20.0);
    }

    #[test]
    fn single_match_and_perfect_tracking() {
        let stats = ErrorStatistics::new(vec![2.0]).unwrap();
        assert_eq!(stats.standard_deviation(), 0.0);
        assert_eq!(stats.rmse(), 2.0);
        assert_eq!(stats.percentage_within(1.0), Ok(0.0));
        let perfect = ErrorStatistics::new(vec![0.0; 3]).unwrap();
        assert_eq!(perfect.rmse(), 0.0);
        assert_eq!(perfect.p95(), 0.0);
        assert_eq!(perfect.percentage_within(0.0), Ok(100.0));
    }

    #[test]
    fn rejects_missing_and_invalid_data() {
        assert_eq!(
            ErrorStatistics::new(vec![]).unwrap_err(),
            StatisticsError::Empty
        );
        let stats = ErrorStatistics::new(vec![0.0]).unwrap();
        for bad in [-1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(ErrorStatistics::new(vec![0.0, bad]).is_err());
            assert!(stats.percentage_within(bad).is_err());
        }
    }
}
