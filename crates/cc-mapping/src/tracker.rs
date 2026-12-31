//! Frame-to-frame association of detections into tracks with stable IDs.

use cc_core::{Position, Track};
use serde::Deserialize;
use thiserror::Error;

/// Tracker settings. Every field has a default, so an empty table is valid.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TrackerConfig {
    /// Largest floor distance in metres between a track's last position and
    /// a detection that can continue it. A detection farther from every
    /// track starts a new one.
    pub gate_m: f64,
    /// Longest time in milliseconds a track can go without a detection and
    /// keep its ID. A track unseen for longer expires.
    pub max_gap_ms: u64,
}

impl Default for TrackerConfig {
    fn default() -> Self {
        Self {
            gate_m: 1.0,
            max_gap_ms: 1_000,
        }
    }
}

/// Tracker settings that cannot be used.
#[derive(Debug, Error, PartialEq)]
pub enum TrackerError {
    /// The distance gate is not a positive, finite number of metres.
    #[error("tracker gate_m must be positive and finite, got {0}")]
    Gate(f64),
}

/// A track the tracker still remembers, measured this frame or held.
#[derive(Debug, Clone)]
struct LiveTrack {
    id: u64,
    position: Position,
    last_seen_ns: u64,
}

/// Turns each frame's detections into tracks whose IDs persist across frames.
///
/// Each frame, tracks unseen for longer than the gap expire, then
/// detections are matched to the remaining tracks closest pair first, as long
/// as the pair is within the gate. Matching uses floor position only (x and
/// y), since most mappers cannot estimate height. Each unmatched detection
/// starts a track with a new ID. IDs start at 1, increase by one and are
/// never reused during the tracker's life.
///
/// A track in a gap is still reported, at its last measured position and
/// with the timestamp of that measurement, so a consumer can tell it is
/// held: its timestamp is older than the frame's.
#[derive(Debug, Clone)]
pub struct Tracker {
    gate_m: f64,
    max_gap_ns: u64,
    next_id: u64,
    tracks: Vec<LiveTrack>,
}

impl Tracker {
    /// Creates a tracker with no tracks.
    ///
    /// # Errors
    /// Returns an error if the gate is not positive and finite.
    pub fn new(config: TrackerConfig) -> Result<Self, TrackerError> {
        if !(config.gate_m.is_finite() && config.gate_m > 0.0) {
            return Err(TrackerError::Gate(config.gate_m));
        }
        Ok(Self {
            gate_m: config.gate_m,
            max_gap_ns: config.max_gap_ms.saturating_mul(1_000_000),
            next_id: 1,
            tracks: Vec::new(),
        })
    }

    /// Associates one frame's detections, captured at `timestamp_ns`, and
    /// returns every live track in ascending ID order.
    ///
    /// A track measured in this frame has `timestamp_ns` as its timestamp. A
    /// track in a gap keeps its last position and the timestamp of its last
    /// measurement.
    ///
    /// Frames are expected in capture order. A detection with a non-finite
    /// floor coordinate is ignored.
    pub fn update(&mut self, timestamp_ns: u64, detections: &[Position]) -> Vec<Track> {
        let max_gap_ns = self.max_gap_ns;
        self.tracks
            .retain(|track| timestamp_ns.saturating_sub(track.last_seen_ns) <= max_gap_ns);

        let mut pairs = Vec::new();
        for (t, track) in self.tracks.iter().enumerate() {
            for (d, detection) in detections.iter().enumerate() {
                let distance = floor_distance(&track.position, detection);
                if distance <= self.gate_m {
                    pairs.push((distance, t, d));
                }
            }
        }
        // Ties break by track then detection order, so the result is
        // reproducible.
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));

        let mut track_taken = vec![false; self.tracks.len()];
        let mut detection_taken = vec![false; detections.len()];
        for (_, t, d) in pairs {
            if track_taken[t] || detection_taken[d] {
                continue;
            }
            track_taken[t] = true;
            detection_taken[d] = true;
            let track = &mut self.tracks[t];
            track.position = detections[d].clone();
            track.last_seen_ns = timestamp_ns;
        }
        for (detection, _) in
            detections
                .iter()
                .zip(&detection_taken)
                .filter(|(detection, taken)| {
                    !**taken && detection.x.is_finite() && detection.y.is_finite()
                })
        {
            let id = self.next_id;
            self.next_id = self.next_id.saturating_add(1);
            self.tracks.push(LiveTrack {
                id,
                position: detection.clone(),
                last_seen_ns: timestamp_ns,
            });
        }

        // New tracks were pushed with ever larger IDs, so this keeps the order.
        self.tracks
            .iter()
            .map(|track| Track {
                id: track.id,
                position: track.position.clone(),
                timestamp: track.last_seen_ns,
            })
            .collect()
    }
}

fn floor_distance(a: &Position, b: &Position) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}
