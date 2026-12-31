//! Descriptive statistics for matched horizontal position errors in metres.
//! Missing estimates belong in coverage counts, never as zero distances.

mod comparison;
mod reliability;
mod statistics;

pub use comparison::{Match, Observation, compare_frame};
pub use reliability::{Coverage, Reliability};
pub use statistics::{ErrorStatistics, ErrorSummary, StatisticsError};
