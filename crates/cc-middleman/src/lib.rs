//! Windowed localisation from raw, phase-coherent CSI.
#![forbid(unsafe_code)]

mod hardware;
mod input;
mod localisation;
mod mdtrack;
mod output;
mod space;

use std::time::{Duration, Instant};

use glam::DVec2;
use input::{SimAdapter, Step};
use localisation::{Floor, Tracker};
use mdtrack::MdTrack;
use thiserror::Error;

pub use hardware::Hardware;
pub use mdtrack::Echo;
pub use output::{Diagnostics, Motion, Score, TrackFrame};
pub use space::{
    DEFAULT_MAX_GRID_BYTES, SpaceConfig, SpaceConfigError, SpaceConfigLoadError, VoxelGrid,
    VoxelGridError, build_planar_occupancy_frame,
};

const LIGHT_SPEED_M_S: f64 = 299_792_458.0;

/// Failures in the fixed installation or the incoming measurements.
#[derive(Debug, Error)]
pub enum Error {
    /// The selected wiring file could not be read.
    #[error("could not read receiver wiring {0}: {1}")]
    Read(std::path::PathBuf, #[source] std::io::Error),
    /// Invalid TOML syntax or settings.
    #[error("invalid receiver wiring: {0}")]
    Config(#[from] toml::de::Error),
    /// A receiver was missing, repeated or incorrectly wired.
    #[error("check the source, ID and two chain indices for receiver {0:?}")]
    Receiver(String),
    /// The session or packet cannot be used by this model.
    #[error("{0}")]
    Invalid(&'static str),
    /// A packet did not follow the session's regular clock.
    #[error("receiver {0:?} reported a repeated, late or off-clock packet at {1} ns")]
    Timing(String, u64),
    /// A receiver failed while reading a packet.
    #[error(transparent)]
    Source(#[from] cc_core::CsiSourceError),
}

struct Estimate {
    id: u64,
    position_m: DVec2,
    velocity_m_s: DVec2,
    last_seen_ns: u64,
}

/// One completed window including the diagnostics needed to compare receivers.
pub struct Update {
    /// Measurements and predictions valid at the window midpoint.
    pub frame: TrackFrame,
    /// In wiring order. None means missing data, Some(empty) means no moving echoes.
    pub echoes: Vec<Option<Vec<Echo>>>,
    /// Session time between the midpoint and the last contributing capture.
    pub window_delay: Duration,
    /// Time spent extracting all receivers' echoes.
    pub extraction: Duration,
    /// Time spent locating and tracking.
    pub localisation: Duration,
}

/// Polling does not wait for future packets or turn a partial window into a miss.
pub enum Poll {
    /// At least one receiver is still waiting for a packet.
    Pending,
    /// One capture slot consumed, no estimate due yet.
    Buffered,
    /// One capture slot consumed and a complete snapshot is ready.
    Update(Update),
    /// Every receiver has finished. No partial window is flushed.
    End,
}

/// One fixed installation, with independent CSI histories and one joint tracker.
pub struct Middleman {
    input: SimAdapter,
    estimator: MdTrack,
    floor: Floor,
    tracker: Tracker,
}

impl Middleman {
    /// Advance at most one capture slot. Stop the session on a source or clock error.
    pub fn poll(&mut self) -> Result<Poll, Error> {
        let (time_ns, end_ns) = match self.input.poll()? {
            Step::Pending => return Ok(Poll::Pending),
            Step::Buffered => return Ok(Poll::Buffered),
            Step::End => return Ok(Poll::End),
            Step::Window {
                midpoint_ns,
                end_ns,
            } => (midpoint_ns, end_ns),
        };

        let start = Instant::now();
        let echoes: Vec<_> = self
            .input
            .receivers
            .iter()
            .map(|r| r.window().map(|samples| self.estimator.extract(samples)))
            .collect();
        let extraction = start.elapsed();

        let start = Instant::now();
        let detections = self.floor.locate(&echoes);
        let estimates = self.tracker.update(time_ns, detections);
        let frame = TrackFrame::new(time_ns, estimates);
        Ok(Poll::Update(Update {
            frame,
            echoes,
            extraction,
            localisation: start.elapsed(),
            window_delay: Duration::from_nanos(end_ns - time_ns),
        }))
    }
}
