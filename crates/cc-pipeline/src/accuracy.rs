//! Descriptive statistics for matched horizontal position errors in metres.
//! Missing estimates belong in coverage counts, never as zero distances.

mod statistics;

pub use statistics::{ErrorStatistics, ErrorSummary, StatisticsError};
