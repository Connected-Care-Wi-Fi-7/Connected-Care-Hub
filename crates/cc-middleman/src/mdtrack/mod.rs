//! Fit moving reflections to one receiver's raw complex measurements.

mod templates;

use std::f64::consts::FRAC_1_SQRT_2;

use num_complex::Complex64 as Complex;

pub(crate) const LENGTH_STEP_M: f64 = 0.02;
const MAX_PATHS: usize = 6;
const MAX_REFINEMENTS: usize = 5;
const COARSE_STRIDE: usize = 8;

/// A total path length averaged over both antennas, and the phase of 1 relative to 0.
#[derive(Debug)]
pub struct Echo {
    /// Mean total path via the reflector to the two antennas in metres.
    pub length_m: f64,
    /// Wrapped phase of antenna 1 relative to 0 in radians.
    pub phase_rad: f64,
    /// Cycles per second, positive for a shortening path.
    pub doppler_hz: f64,
    /// Magnitude of the complex gain of the fitted unit wave.
    pub strength: f64,
}

// Keep the winning bins so a refinement starts on the same echo.
struct Fit {
    motion: usize,
    delay: usize,
    phase: f64,
    gain: Complex,
    model: Vec<Complex>,
}

pub(crate) struct MdTrack {
    tones: usize,
    delay: Vec<Vec<Complex>>,
    doppler: Vec<Vec<Complex>>,
    frequencies: Vec<f64>,
}

fn energy(signal: &[Complex]) -> f64 {
    signal.iter().map(Complex::norm_sqr).sum()
}

fn dot(a: &[Complex], b: &[Complex]) -> Complex {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Keep the first maximum, including when neighbouring bins tie.
fn strongest(indices: impl Iterator<Item = usize>, mut power: impl FnMut(usize) -> f64) -> usize {
    let mut best = (0, -1.0);
    for i in indices {
        let value = power(i);
        if value > best.1 {
            best = (i, value);
        }
    }
    best.0
}

impl MdTrack {
    fn fit(&self, signal: &[Complex], previous: Option<&Fit>) -> Fit {
        let width = 2 * self.tones;
        let mut spectrum = vec![Complex::default(); width];
        let mut project = |i: usize| {
            spectrum.fill(Complex::default());
            for (row, weight) in signal.chunks_exact(width).zip(&self.doppler[i]) {
                for (sum, sample) in spectrum.iter_mut().zip(row) {
                    *sum += sample * weight;
                }
            }
            energy(&spectrum)
        };
        // Initially the phases are unknown. Add powers across channels instead.
        let motion = match previous {
            Some(fit) => fit.motion,
            None => strongest((0..self.doppler.len()).step_by(COARSE_STRIDE), &mut project),
        };
        project(motion);
        let (a, b) = spectrum.split_at(self.tones);
        let delay = match previous {
            Some(fit) => fit.delay,
            None => strongest(0..self.delay.len(), |i| {
                dot(a, &self.delay[i]).norm_sqr() + dot(b, &self.delay[i]).norm_sqr()
            }),
        };
        let reference = dot(a, &self.delay[delay]);
        let phase = (dot(b, &self.delay[delay]) * reference.conj()).arg();
        let antennas = [Complex::ONE, Complex::cis(phase)].map(|v| v * FRAC_1_SQRT_2);

        // Align the two antennas to refine delay, then align tones to refine motion.
        let combined: Vec<_> = a
            .iter()
            .zip(b)
            .map(|(x, y)| antennas[0].conj() * x + antennas[1].conj() * y)
            .collect();
        let delay = strongest(0..self.delay.len(), |i| {
            dot(&combined, &self.delay[i]).norm_sqr()
        });
        let response: Vec<_> = antennas
            .iter()
            .flat_map(|antenna| {
                self.delay[delay]
                    .iter()
                    .map(move |tone| antenna.conj() * tone)
            })
            .collect();
        let series: Vec<_> = signal
            .chunks_exact(width)
            .map(|row| dot(row, &response))
            .collect();
        let motion = strongest(0..self.doppler.len(), |i| {
            dot(&self.doppler[i], &series).norm_sqr()
        });
        let gain = dot(&self.doppler[motion], &series);

        let mut model = Vec::with_capacity(signal.len());
        for wave in &self.doppler[motion] {
            let amplitude = gain * wave.conj();
            model.extend(response.iter().map(|v| amplitude * v.conj()));
        }
        Fit {
            motion,
            delay,
            phase,
            gain,
            model,
        }
    }

    /// Consume one complete window in [packet, antenna, tone] order.
    pub fn extract(&self, mut residual: Vec<Complex>) -> Vec<Echo> {
        let width = 2 * self.tones;
        let mut mean = vec![Complex::default(); width];
        for row in residual.chunks_exact(width) {
            for (sum, value) in mean.iter_mut().zip(row) {
                *sum += value;
            }
        }
        let count = residual.len() / width;
        for value in &mut mean {
            *value /= count as f64;
        }
        for (sample, background) in residual.iter_mut().zip(mean.iter().cycle()) {
            *sample -= background;
        }
        let initial = energy(&residual);
        let mut fits = Vec::new();
        if initial < 1e-16 {
            return Vec::new();
        }

        for _ in 0..MAX_PATHS {
            let fit = self.fit(&residual, None);
            let noise = energy(&residual) / residual.len() as f64;
            if fit.gain.norm_sqr() < (20.0 * noise).max(0.003 * initial) {
                break;
            }
            for (value, echo) in residual.iter_mut().zip(&fit.model) {
                *value -= echo;
            }
            fits.push(fit);

            for _ in 0..MAX_REFINEMENTS {
                let before = energy(&residual);
                for fit in &mut fits {
                    // Restore only this echo. The others stay cancelled during its refit.
                    for (value, echo) in residual.iter_mut().zip(&fit.model) {
                        *value += echo;
                    }
                    *fit = self.fit(&residual, Some(fit));
                    for (value, echo) in residual.iter_mut().zip(&fit.model) {
                        *value -= echo;
                    }
                }
                if energy(&residual) >= 0.999 * before {
                    break;
                }
            }
        }
        fits.into_iter()
            .map(|fit| Echo {
                length_m: fit.delay as f64 * LENGTH_STEP_M,
                phase_rad: fit.phase,
                doppler_hz: self.frequencies[fit.motion],
                strength: fit.gain.norm(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
