//! Room space configuration, voxel grid and planar occupancy projection.

mod config;
mod grid;

use cc_core::{OccupancyFrame, OccupancyState, Position};

pub use config::{DEFAULT_MAX_GRID_BYTES, SpaceConfig, SpaceConfigError, SpaceConfigLoadError};
pub use grid::{VoxelGrid, VoxelGridError};

/// Projects floor-plan positions onto the grid at the given capture timestamp.
///
/// Each in-room position contributes a centroid with unknown height and marks
/// its lowest voxel. Positions that share a voxel retain separate centroids.
/// Out-of-room positions are skipped and unmarked voxels remain unknown.
pub fn build_planar_occupancy_frame(
    grid: &VoxelGrid,
    positions: impl IntoIterator<Item = [f64; 2]>,
    timestamp_ns: u64,
) -> OccupancyFrame {
    let mut occupancy = grid.occupancy().clone();
    let mut centroids = Vec::new();
    for [x, y] in positions {
        let Ok(voxel) = grid.world_to_voxel([x, y, occupancy.origin[2]]) else {
            continue;
        };
        let Ok(index) = grid.cell_index(voxel) else {
            continue;
        };
        occupancy.cells[index] = OccupancyState::Occupied;
        centroids.push(Position { x, y, z: None });
    }
    OccupancyFrame {
        timestamp: timestamp_ns,
        grid: occupancy,
        centroids,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_planar_occupancy_frame_marks_in_room_cells_and_skips_out_of_bounds() {
        let space =
            SpaceConfig::from_toml(include_str!("../../../../config/space.example.toml")).unwrap();
        let grid = VoxelGrid::new(&space).unwrap();
        let cell_a = grid
            .cell_index(grid.world_to_voxel([1.1, 1.1, 0.0]).unwrap())
            .unwrap();

        // Two positions inside the same voxel + one out of bounds.
        let frame =
            build_planar_occupancy_frame(&grid, [[1.1, 1.1], [1.15, 1.15], [99.0, 1.0]], 42);
        assert_eq!(frame.timestamp, 42);
        assert_eq!(frame.centroids.len(), 2);
        assert!(frame.centroids.iter().all(|c| c.z.is_none()));
        assert!(matches!(frame.grid.cells[cell_a], OccupancyState::Occupied));
        let occupied = frame
            .grid
            .cells
            .iter()
            .filter(|s| matches!(s, OccupancyState::Occupied))
            .count();
        assert_eq!(occupied, 1);
    }
}
