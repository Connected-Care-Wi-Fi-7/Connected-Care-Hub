//! Convert each confirmed estimate to a complete snapshot keyed by temporary ID.

mod score;
pub use score::Score;
use std::collections::BTreeMap;

use cc_core::{OccupancyFrame, Position, Track};

use crate::{Estimate, localisation::assignment::assign};

/// Per-ID motion accompanying the viewer's existing floor track.
#[derive(Debug, Clone)]
pub struct Motion {
    /// Velocity along the room's x and y axes, in metres per second.
    pub velocity_m_s: [f64; 2],
    /// Window midpoint of the latest matching measurement.
    pub last_seen_ns: u64,
    /// True only when the current position has no new measurement.
    pub predicted: bool,
}

/// Complete set of confirmed tracks at one window midpoint.
#[derive(Debug)]
pub struct TrackFrame {
    /// Estimate time in nanoseconds relative to the first capture.
    pub timestamp_ns: u64,
    /// Every live ID, in creation order. An empty list clears the display.
    pub tracks: Vec<Track>,
    /// Support and velocity keyed by the same IDs.
    pub motion: BTreeMap<u64, Motion>,
}

impl TrackFrame {
    pub(crate) fn new(timestamp_ns: u64, estimates: Vec<Estimate>) -> Self {
        let mut tracks = Vec::new();
        let mut motion = BTreeMap::new();
        for estimate in estimates {
            let id = estimate.id;
            tracks.push(Track {
                id,
                position: Position {
                    x: estimate.position_m.x,
                    y: estimate.position_m.y,
                    z: None,
                },
                timestamp: timestamp_ns,
            });
            motion.insert(
                id,
                Motion {
                    velocity_m_s: estimate.velocity_m_s.to_array(),
                    last_seen_ns: estimate.last_seen_ns,
                    predicted: estimate.last_seen_ns != timestamp_ns,
                },
            );
        }
        Self {
            timestamp_ns,
            tracks,
            motion,
        }
    }

    /// Project current measurements onto the caller's display grid.
    /// Predictions remain separate so they never mark a cell as observed.
    pub fn occupancy(
        &self,
        project: impl FnOnce(Vec<[f64; 2]>, u64) -> OccupancyFrame,
    ) -> OccupancyFrame {
        let points = self
            .tracks
            .iter()
            .filter(|t| self.motion.get(&t.id).is_some_and(|m| !m.predicted))
            .map(|t| [t.position.x, t.position.y])
            .collect();
        project(points, self.timestamp_ns)
    }

    /// Match truth to published tracks once per ID within the prototype's 2 m
    /// scoring gate. Called after inference, only for simulator diagnostics.
    pub fn errors(&self, truth: &[Track]) -> Vec<(u64, u64, f64)> {
        let points = |tracks: &[Track]| {
            tracks
                .iter()
                .map(|t| glam::DVec2::new(t.position.x, t.position.y))
                .collect::<Vec<_>>()
        };
        let actual = points(truth);
        let estimated = points(&self.tracks);
        assign(&actual, &estimated, 2.0)
            .into_iter()
            .map(|(i, j)| {
                (
                    truth[i].id,
                    self.tracks[j].id,
                    actual[i].distance(estimated[j]),
                )
            })
            .collect()
    }
}

/// Per-window details for the viewer and offline comparisons.
#[derive(Debug, Clone)]
pub struct Diagnostics {
    /// Per-track support at the time shown on screen.
    pub motion: BTreeMap<u64, Motion>,
    /// Echo counts by receiver. Missing windows are distinct from zero echoes.
    pub echo_counts: Vec<Option<usize>>,
    /// One-to-one matches as (scripted ID, estimated ID, horizontal error in metres).
    pub matches: Vec<(u64, u64, f64)>,
}

impl Diagnostics {
    /// Mean horizontal error over matched people, unavailable when none matched.
    pub fn mean_error_m(&self) -> Option<f64> {
        let n = self.matches.len();
        (n > 0).then(|| self.matches.iter().map(|&(_, _, error)| error).sum::<f64>() / n as f64)
    }

    /// Return only new observations for zone rules.
    pub fn measured(&self, tracks: &[Track]) -> Vec<Track> {
        tracks
            .iter()
            .filter(|t| self.motion.get(&t.id).is_some_and(|m| !m.predicted))
            .cloned()
            .collect()
    }
}

impl crate::Update {
    /// Separate viewer state and simulator diagnostics after tracking finishes.
    pub fn into_view(self, truth: &[Track]) -> (Vec<Track>, Diagnostics) {
        let matches = self.frame.errors(truth);
        let echo_counts = self
            .echoes
            .iter()
            .map(|link| link.as_ref().map(Vec::len))
            .collect();
        let diagnostics = Diagnostics {
            motion: self.frame.motion,
            echo_counts,
            matches,
        };
        (self.frame.tracks, diagnostics)
    }
}

#[cfg(test)]
mod tests;
