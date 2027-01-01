//! Resolve the capture wiring against the supplied radio geometry once at startup.

use std::collections::BTreeMap;

use cc_core::{CsiSession, CsiSource, OccupancyGrid};
use glam::DVec2;
use serde::Deserialize;

use crate::{
    Error, LIGHT_SPEED_M_S, Middleman,
    input::{Receiver, SimAdapter},
    localisation::{Floor, GRID_M, Tracker},
    mdtrack::{LENGTH_STEP_M, MdTrack},
};

/// Receiver IDs and CSI channel order for a fixed installation.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hardware {
    receivers: Vec<Wiring>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wiring {
    id: String,
    chains: [usize; 2],
}

impl Hardware {
    /// Load receiver wiring from a local configuration file.
    pub fn load(path: &std::path::Path) -> Result<Self, Error> {
        let text = std::fs::read_to_string(path).map_err(|e| Error::Read(path.to_owned(), e))?;
        Self::from_toml(&text)
    }

    /// Read the wiring from TOML. Physical coordinates come from the active layout.
    pub fn from_toml(text: &str) -> Result<Self, Error> {
        Ok(toml::from_str(text)?)
    }

    /// Bind one two-antenna source per receiver ID, in metres and session time.
    /// Reject incompatible radio settings before reading the first capture.
    pub fn connect<S: CsiSource + 'static>(
        self,
        mut streams: BTreeMap<String, S>,
        rate_hz: u64,
        room: &OccupancyGrid,
        router: [f64; 3],
        mut antennas: BTreeMap<String, Vec<[f64; 3]>>,
    ) -> Result<Middleman, Error> {
        let count = self.receivers.len();
        if count == 0 || streams.len() != count || antennas.len() != count {
            return Err(Error::Invalid(
                "wiring must name every receiver exactly once",
            ));
        }
        let mut receivers = Vec::new();
        let mut pairs = Vec::new();
        let mut session: Option<CsiSession> = None;
        for Wiring { id, chains } in self.receivers {
            let source = streams
                .remove(&id)
                .ok_or_else(|| Error::Receiver(id.clone()))?;
            let positions = antennas
                .remove(&id)
                .ok_or_else(|| Error::Receiver(id.clone()))?;
            let radio = source.session();
            let common = session.get_or_insert_with(|| radio.clone());
            if radio.layout.tx_count != 1
                || radio.layout.rx_count != 2
                || radio.layout.subcarrier_indices != common.layout.subcarrier_indices
                || radio.center_frequency_hz != common.center_frequency_hz
                || radio.subcarrier_spacing_hz != common.subcarrier_spacing_hz
                || radio.channel_bandwidth_hz != common.channel_bandwidth_hz
                || radio.amplitude_convention != common.amplitude_convention
            {
                return Err(Error::Invalid(
                    "expected one TX, two chains and a common radio channel",
                ));
            }
            if positions.len() != 2 || !matches!(chains, [0, 1] | [1, 0]) {
                return Err(Error::Receiver(id));
            }
            // Coordinates are in physical antenna order. The wiring maps them
            // to CSI channel numbers, which may be reversed by cabling.
            pairs.push([xy(positions[0]), xy(positions[1])]);
            receivers.push(Receiver::new(id, chains, Box::new(source)));
        }

        let radio = session.ok_or(Error::Invalid("no receiver session"))?;
        let tones = &radio.layout.subcarrier_indices;
        if tones.len() < 2
            || tones.windows(2).any(|t| t[0] >= t[1])
            || radio.subcarrier_spacing_hz == 0
        {
            return Err(Error::Invalid(
                "need at least two increasing tone frequencies",
            ));
        }
        let offsets: Vec<_> = tones
            .iter()
            .map(|&i| f64::from(i) * f64::from(radio.subcarrier_spacing_hz))
            .collect();
        let carrier = radio.center_frequency_hz as f64;
        if carrier == 0.0 || carrier + offsets[0] <= 0.0 {
            return Err(Error::Invalid("tone frequencies must be positive"));
        }
        let half_wave = LIGHT_SPEED_M_S / (2.0 * (carrier + offsets[offsets.len() - 1]));
        for [a, b] in &pairs {
            let spacing = a.distance(*b);
            if !(spacing > 0.0 && spacing <= half_wave) {
                return Err(Error::Invalid(
                    "antenna separation must be positive and at most half the shortest wavelength",
                ));
            }
        }

        let size = xy(room.extent);
        let max_path_m = 2.0 * size.length();
        // Bound the precomputed search tables before converting dimensions to integers.
        if !(40..=1000).contains(&rate_hz)
            || !size.is_finite()
            || size.min_element() <= 0.0
            || !xy(room.origin).is_finite()
            || !xy(router).is_finite()
            || (size / GRID_M).ceil().element_product() * count as f64 > 2_000_000.0
            || (max_path_m / LENGTH_STEP_M).ceil() * offsets.len() as f64 > 4_000_000.0
        {
            return Err(Error::Invalid(
                "expected 40–1000 Hz and a finite room within the search table budget",
            ));
        }
        // Match Python round() at half integers: 200 / 16 = 12.5 rounds to 12.
        let samples = 2 * (rate_hz as f64 / 16.0).round_ties_even() as usize + 1;
        Ok(Middleman {
            input: SimAdapter::new(receivers, rate_hz, samples as u64),
            estimator: MdTrack::new(&offsets, max_path_m, rate_hz as usize, samples),
            floor: Floor::new(
                xy(room.origin),
                size,
                xy(router),
                &pairs,
                LIGHT_SPEED_M_S / carrier,
            ),
            tracker: Tracker::default(),
        })
    }
}

fn xy([x, y, _]: [f64; 3]) -> DVec2 {
    DVec2::new(x, y)
}

#[cfg(test)]
mod tests;
