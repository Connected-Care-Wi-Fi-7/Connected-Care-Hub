//! Headless evaluation output. Both formats use the same run and thresholds.
use anyhow::{Context, Result};
use cc_pipeline::{GroundTruthInputs, HeightSource};
use std::path::Path;

mod csv;
mod output;
mod terminal;
pub(super) use csv::Export;
pub(super) use output::validate as validate_outputs;

pub(super) struct Run {
    scene: String,
    trajectory_id: u64,
    config: String,
    mode: &'static str,
    occupants: usize,
    seed: u64,
    route_seeds: Vec<(u64, u64)>,
    origin: [f64; 3],
    dimensions: [f64; 3],
    voxel: f64,
    channel: cc_sim::Channel,
    sources: [bool; 2],
    hz: u64,
    receiver: String,
    router: [f64; 3],
    antennas: Vec<[f64; 3]>,
    reflector: f64,
    noise: bool,
    attenuation: bool,
}

// Stable FNV-1a label for the resolved motion paths, independent of TOML formatting.
// This distinguishes same-named scenes, including generated paths.
fn trajectory_id(scene: &cc_sim::Scene) -> u64 {
    let mut id = 0xcbf2_9ce4_8422_2325_u64;
    let mut add = |word: u64| {
        for byte in word.to_le_bytes() {
            id = (id ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    add(scene.duration_ms());
    for occupant in scene.occupants() {
        add(occupant.id);
        add(occupant.keyframes.len() as u64);
        for pose in &occupant.keyframes {
            add(pose.time_ms);
            add(pose.x_m.to_bits());
            add(pose.y_m.to_bits());
            add(pose.height_m.to_bits());
        }
    }
    id
}

fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

impl Run {
    pub(super) fn new(config: &Path, inputs: &GroundTruthInputs) -> Result<Self> {
        let real = inputs
            .real_stages
            .as_ref()
            .context("evaluation requires real stages")?;
        let geometry = cc_pipeline::Geometry::from_layout(&real.layout, &inputs.space)?;
        let occupants = inputs.scene.occupants().len();
        let mode = match occupants {
            0 => "empty",
            1 => "single-baseline",
            _ => "multi-diagnostic",
        };
        Ok(Self {
            scene: filename(&inputs.scene_path),
            trajectory_id: trajectory_id(&inputs.scene),
            config: filename(config),
            mode,
            occupants,
            seed: inputs.seed,
            route_seeds: inputs.scene.route_seeds().to_vec(),
            origin: inputs.space.origin,
            dimensions: [inputs.space.width, inputs.space.depth, inputs.space.height],
            voxel: inputs.space.voxel_size,
            channel: real.layout.channel(),
            sources: [false; 2],
            hz: inputs.frame_rate_hz,
            receiver: geometry.receiver,
            router: geometry.router,
            reflector: real.reflector_height_m.unwrap_or(geometry.antennas[0][2]),
            antennas: geometry.antennas,
            noise: real.layout.noise_enabled(),
            attenuation: real.layout.distance_attenuation_enabled(),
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
