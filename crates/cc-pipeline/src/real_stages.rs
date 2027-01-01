//! Adapts `cc-middleman` and `cc-alerts` to the pipeline on simulated CSI.

use std::sync::mpsc::Receiver;

use cc_alerts::AlertRulesError;
use cc_core::{AlertSink, PluginConfig};
use cc_middleman::SpaceConfig;
use cc_sim::{InvalidFrameRate, Scene, recording::Pacing};
use thiserror::Error;

use crate::{
    config::RealStagesInputs,
    delivery::DeliveryError,
    factory::{BuildStagesError, SpawnGroundTruthError},
    pipeline::{IngestClock, PipelineError, PipelineOutput, RunningPipeline},
};

/// Simulator settings shared by the viewer and the headless runner.
pub struct Simulation {
    /// Scripted or generated walk used to synthesise the radio measurements.
    pub scene: Scene,
    /// Captures per second per receiver.
    pub rate_hz: u64,
    /// Noise seed, independent of the scene's route seed.
    pub seed: u64,
    /// Real time for display or unpaced for evaluation.
    pub pacing: Pacing,
    /// Maximum captures per receiver, including warm-up.
    pub frame_limit: Option<u64>,
}

impl Simulation {
    /// Start windowed mD-Track localisation and alert delivery on simulated CSI.
    ///
    /// # Errors
    /// Returns an error if the fall classifier is not `"fake"`, or if the
    /// receiver wiring, space, simulator or alert logs cannot be initialised.
    pub fn spawn(
        self,
        config: &PluginConfig,
        space: &SpaceConfig,
        inputs: &RealStagesInputs,
        sink: Box<dyn AlertSink>,
        clock: Option<IngestClock>,
    ) -> Result<(RunningPipeline, Receiver<PipelineOutput>), SpawnRealStagesError> {
        if !matches!(
            config.fall_classifier,
            cc_core::FallClassifierSelection::Fake
        ) {
            return Err(SpawnRealStagesError::HeightUnavailable);
        }
        crate::localisation::spawn(self, inputs.middleman.clone(), space, inputs, sink, clock)
    }
}

/// A failure starting the real-stage pipeline.
#[derive(Debug, Error)]
pub enum SpawnRealStagesError {
    /// The mD-Track installation could not be loaded or validated.
    #[error(transparent)]
    Middleman(#[from] cc_middleman::Error),
    /// Floor estimates cannot supply the threshold fall classifier.
    #[error("mD-Track requires fall_classifier = \"fake\"")]
    HeightUnavailable,
    /// The frame rate is invalid.
    #[error(transparent)]
    FrameRate(#[from] InvalidFrameRate),
    /// The space, its grid or the plug-in stages are invalid, or the threads
    /// could not start.
    #[error(transparent)]
    Spawn(#[from] SpawnGroundTruthError),
    /// The alert zones cannot be used together.
    #[error(transparent)]
    Rules(#[from] AlertRulesError),
    /// An alert log could not be opened.
    #[error(transparent)]
    Log(#[from] DeliveryError),
}

impl From<BuildStagesError> for SpawnRealStagesError {
    fn from(error: BuildStagesError) -> Self {
        Self::Spawn(error.into())
    }
}

impl From<PipelineError> for SpawnRealStagesError {
    fn from(error: PipelineError) -> Self {
        Self::Spawn(error.into())
    }
}
