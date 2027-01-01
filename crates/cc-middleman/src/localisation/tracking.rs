//! Associate successive floor detections using a constant-velocity Kalman filter.

use glam::DVec2;

use super::{Detections, assignment::assign};
use crate::Estimate;

const CONFIRMATIONS: u32 = 3;
const MATCH_M: f64 = 0.55;
const ISOLATED_M: f64 = 0.30;
const EXPIRE_NS: u64 = 450_000_000;
const COAST_DAMPING_PER_S: f64 = 5.0;
const ACCELERATION_STD_M_S2: f64 = 2.0;
const POSITION_STD_M: f64 = 0.06;

#[derive(Default)]
pub(crate) struct Tracker {
    active: Vec<Target>,
    next_id: u64,
    previous_ns: u64,
}

struct Target {
    id: u64,
    position: DVec2,
    velocity: DVec2,
    // Both axes use the same symmetric 2x2 position/velocity covariance.
    position_var: f64,
    covariance: f64,
    velocity_var: f64,
    last_seen_ns: u64,
    hits: u32,
}

impl Target {
    fn predict(&mut self, dt: f64) {
        self.position += self.velocity * dt;

        // Propagate uncertainty in velocity and allow for an unknown acceleration.
        let dv = ACCELERATION_STD_M_S2 * dt;
        let dx = dv * dt / 2.0;
        self.position_var += dt * (2.0 * self.covariance + dt * self.velocity_var) + dx * dx;
        self.covariance += dt * self.velocity_var + dx * dv;
        self.velocity_var += dv * dv;
    }

    fn correct(&mut self, position: DVec2, time_ns: u64) {
        let variance = self.position_var + POSITION_STD_M.powi(2);
        let position_gain = self.position_var / variance;
        let velocity_gain = self.covariance / variance;
        let error = position - self.position;
        self.position += position_gain * error;
        self.velocity += velocity_gain * error;
        self.velocity_var -= velocity_gain * self.covariance;
        self.covariance -= position_gain * self.covariance;
        self.position_var -= position_gain * self.position_var;
        self.last_seen_ns = time_ns;
        self.hits = self.hits.saturating_add(1);
    }
}

impl Tracker {
    pub fn update(&mut self, time_ns: u64, detections: Detections) -> Vec<Estimate> {
        let dt = (time_ns - self.previous_ns) as f64 * 1e-9;
        self.previous_ns = time_ns;
        for target in &mut self.active {
            target.predict(dt);
        }
        let predicted: Vec<_> = self.active.iter().map(|t| t.position).collect();
        let mut matched = vec![false; detections.positions.len()];
        for (row, col) in assign(&predicted, &detections.positions, MATCH_M) {
            self.active[row].correct(detections.positions[col], time_ns);
            matched[col] = true;
        }

        // Only an unmatched, confirmed target may accept one receiver's vote.
        let waiting: Vec<_> = self
            .active
            .iter()
            .enumerate()
            .filter(|(_, t)| t.hits >= CONFIRMATIONS && t.last_seen_ns != time_ns)
            .map(|(i, _)| i)
            .collect();
        let positions: Vec<_> = waiting.iter().map(|&i| predicted[i]).collect();
        for (row, col) in assign(&positions, &detections.isolated, ISOLATED_M) {
            self.active[waiting[row]].correct(detections.isolated[col], time_ns);
        }

        for (i, point) in detections.positions.into_iter().enumerate() {
            // A second peak near an existing prediction may be from the same person.
            if matched[i] || predicted.iter().any(|p| point.distance(*p) < MATCH_M) {
                continue;
            }
            self.next_id += 1;
            self.active.push(Target {
                id: self.next_id,
                position: point,
                velocity: DVec2::ZERO,
                position_var: 0.01,
                covariance: 0.0,
                velocity_var: 1.0,
                last_seen_ns: time_ns,
                hits: 1,
            });
        }

        // Damp velocity on unmatched steps so a stopping occupant settles
        // instead of sliding at full speed until expiry.
        let decay = (-COAST_DAMPING_PER_S * dt).exp();
        for target in &mut self.active {
            if target.last_seen_ns != time_ns {
                target.velocity *= decay;
            }
        }

        // A tentative track needs consecutive hits. A confirmed one can coast briefly.
        self.active.retain(|t| {
            t.last_seen_ns == time_ns
                || (t.hits >= CONFIRMATIONS && time_ns - t.last_seen_ns < EXPIRE_NS)
        });
        self.active
            .iter()
            .filter(|t| t.hits >= CONFIRMATIONS)
            .map(|t| Estimate {
                id: t.id,
                position_m: t.position,
                velocity_m_s: t.velocity,
                last_seen_ns: t.last_seen_ns,
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "tracking_tests.rs"]
mod tests;
