//! Build the reference waves shared by all receivers and windows.

use std::f64::consts::TAU;

use super::{Complex, LENGTH_STEP_M, MdTrack, energy};
use crate::LIGHT_SPEED_M_S;

/// Normalise conjugated templates once. A dot product then gives complex gain.
fn normalise(wave: &mut [Complex]) {
    let norm = energy(wave).sqrt();
    for value in wave {
        *value /= norm;
    }
}

impl MdTrack {
    pub fn new(offsets_hz: &[f64], max_path_m: f64, rate: usize, samples: usize) -> Self {
        let mut delay = Vec::new();
        for i in 0..(max_path_m / LENGTH_STEP_M).ceil() as usize {
            let seconds = i as f64 * LENGTH_STEP_M / LIGHT_SPEED_M_S;
            // The unknown phase at the carrier goes into the gain.
            let mut wave: Vec<_> = offsets_hz
                .iter()
                .map(|f| Complex::cis(TAU * seconds * f))
                .collect();
            normalise(&mut wave);
            delay.push(wave);
        }

        // Quarter-Hz bins over [-rate/2, rate/2). A stationary wave would vanish
        // when we subtract its mean, so leave the zero bin out.
        let half = 2 * rate as i32;
        let mut frequencies = Vec::new();
        let mut doppler = Vec::new();
        for bin in (-half..half).filter(|&bin| bin != 0) {
            let hz = f64::from(bin) / 4.0;
            let mut wave: Vec<_> = (0..samples)
                .map(|i| Complex::cis(-TAU * hz * i as f64 / rate as f64))
                .collect();
            let mean = wave.iter().sum::<Complex>() / samples as f64;
            for value in &mut wave {
                *value -= mean;
            }
            normalise(&mut wave);
            frequencies.push(hz);
            doppler.push(wave);
        }
        Self {
            tones: offsets_hz.len(),
            delay,
            doppler,
            frequencies,
        }
    }
}
