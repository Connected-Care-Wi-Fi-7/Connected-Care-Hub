//! Deprecated: replaced by `cc-middleman`.

#![deprecated(note = "Replaced by cc-middleman.")]
#![forbid(unsafe_code)]

mod config;
mod grid;
mod occupancy;

pub use config::{DEFAULT_MAX_GRID_BYTES, SpaceConfig, SpaceConfigError, SpaceConfigLoadError};
pub use grid::{VoxelGrid, VoxelGridError};
pub use occupancy::{PlanarMapper, PlanarMapperError, build_planar_occupancy_frame};
