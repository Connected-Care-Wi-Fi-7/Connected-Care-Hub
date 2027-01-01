use std::f64::consts::{PI, TAU};

use super::*;
use crate::LIGHT_SPEED_M_S;

fn offsets_hz() -> Vec<f64> {
    (-64..=64_i32)
        .step_by(2)
        .map(|k| f64::from(k) * 8.0 * 78_125.0)
        .collect()
}

fn synth_window(
    offsets: &[f64],
    rate: usize,
    samples: usize,
    echoes: &[(f64, f64, f64, f64)],
) -> Vec<Complex> {
    let mut out = vec![Complex::default(); samples * 2 * offsets.len()];
    let width = 2 * offsets.len();
    for p in 0..samples {
        let t = p as f64 / rate as f64;
        for (a, ant_idx) in [0.0, 1.0].into_iter().enumerate() {
            for (k, &f) in offsets.iter().enumerate() {
                let mut sum = Complex::default();
                for &(length_m, phase_rad, doppler_hz, amp) in echoes {
                    let angle = TAU * doppler_hz * t + ant_idx * phase_rad
                        - TAU * (length_m / LIGHT_SPEED_M_S) * f;
                    sum += Complex::cis(angle) * amp;
                }
                out[p * width + a * offsets.len() + k] = sum;
            }
        }
    }
    out
}

fn wrapped_diff(a: f64, b: f64) -> f64 {
    let d = (a - b).abs() % TAU;
    if d > PI { TAU - d } else { d }
}

#[test]
fn stationary_signal_produces_no_echoes() {
    let offsets = offsets_hz();
    let md = MdTrack::new(&offsets, 12.0, 200, 25);
    let signal = synth_window(&offsets, 200, 25, &[(4.2, 0.7, 0.0, 1.0)]);
    assert!(md.extract(signal).is_empty());
}

#[test]
fn extracts_single_moving_echo_length_phase_and_doppler() {
    let offsets = offsets_hz();
    let md = MdTrack::new(&offsets, 12.0, 200, 25);
    // Include a strong static direct path alongside one moving reflection.
    let signal = synth_window(
        &offsets,
        200,
        25,
        &[(3.0, 0.0, 0.0, 5.0), (5.40, 1.15, 22.0, 1.0)],
    );
    let echoes = md.extract(signal);
    assert_eq!(echoes.len(), 1);
    assert!((echoes[0].length_m - 5.40).abs() <= LENGTH_STEP_M + 1e-9);
    assert!(wrapped_diff(echoes[0].phase_rad, 1.15) < 0.05);
    assert!((echoes[0].doppler_hz - 22.0).abs() <= 0.5);
}

#[test]
fn separates_two_simultaneous_moving_echoes() {
    let offsets = offsets_hz();
    let md = MdTrack::new(&offsets, 12.0, 200, 25);
    let targets = [(4.00, -0.8, 18.0, 1.0), (7.60, 1.2, -26.0, 0.85)];
    let signal = synth_window(&offsets, 200, 25, &targets);
    let echoes = md.extract(signal);
    assert_eq!(echoes.len(), 2);
    for &(length_m, phase_rad, doppler_hz, _) in &targets {
        assert!(
            echoes.iter().any(|e| {
                (e.length_m - length_m).abs() <= 0.06
                    && wrapped_diff(e.phase_rad, phase_rad) < 0.15
                    && (e.doppler_hz - doppler_hz).abs() <= 1.0
            }),
            "missing target ({length_m}, {phase_rad}, {doppler_hz}) in {echoes:?}"
        );
    }
}
