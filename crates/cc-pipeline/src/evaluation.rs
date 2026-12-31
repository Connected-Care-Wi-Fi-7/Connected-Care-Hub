//! Headless evaluation output. Both formats use the same run and thresholds.
use anyhow::{Context, Result};
use cc_pipeline::{GroundTruthInputs, HeightSource};
use std::path::Path;

mod csv;
mod output;
pub(super) use csv::Export;
mod terminal;
pub(super) use output::validate as validate_outputs;

pub(super) struct Run {
    scene: String,
    seed: u64,
    route_seeds: Vec<(u64, u64)>,
    sources: [bool; 2],
    hz: u64,
    receiver: String,
    reflector: f64,
}

fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

impl Run {
    pub(super) fn new(_config: &Path, inputs: &GroundTruthInputs) -> Result<Self> {
        let real = inputs
            .real_stages
            .as_ref()
            .context("evaluation requires real stages")?;
        let geometry = cc_pipeline::Geometry::from_layout(&real.layout, &inputs.space)?;
        Ok(Self {
            scene: filename(&inputs.scene_path),
            seed: inputs.seed,
            route_seeds: inputs.scene.route_seeds().to_vec(),
            sources: [false; 2],
            hz: inputs.frame_rate_hz,
            receiver: geometry.receiver,
            reflector: real.reflector_height_m.unwrap_or(geometry.antennas[0][2]),
        })
    }

    pub(super) fn observe_height(&mut self, source: HeightSource) {
        match source {
            HeightSource::Scripted => self.sources[0] = true,
            HeightSource::Mapped => self.sources[1] = true,
        }
    }

    fn height_source(&self) -> &'static str {
        match self.sources {
            [true, false] => "scripted",
            [false, true] => "mapped",
            [true, true] => "mixed",
            [false, false] => "unavailable",
        }
    }

    fn route_seeds(&self) -> String {
        self.route_seeds
            .iter()
            .map(|(id, seed)| format!("{id}:{seed}"))
            .collect::<Vec<_>>()
            .join(";")
    }
}

fn optional(value: Option<impl ToString>) -> String {
    value.map(|v| v.to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_uses_the_observed_height_provenance() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/demo.example.toml");
        let (_, inputs) = cc_pipeline::load_pipeline_config(&path).unwrap();
        let mut run = Run::new(&path, &inputs.unwrap()).unwrap();
        assert_eq!(run.height_source(), "unavailable");
        run.observe_height(HeightSource::Mapped);
        assert_eq!(run.height_source(), "mapped");
        run.observe_height(HeightSource::Scripted);
        assert_eq!(run.height_source(), "mixed");
    }
}
