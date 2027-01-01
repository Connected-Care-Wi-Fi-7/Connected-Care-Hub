//! Compare measured echoes against the lengths and phases expected on the floor.

pub(crate) mod assignment;
mod tracking;

use std::f64::consts::{PI, TAU};

use glam::DVec2;

use crate::mdtrack::Echo;

pub(crate) use tracking::Tracker;

pub(crate) const GRID_M: f64 = 0.05;
const LENGTH_TOLERANCE_M: f64 = 0.4;
const PHASE_TOLERANCE_RAD: f64 = 0.4;
const CLUSTER_M: f64 = 0.35;

pub(crate) struct Floor {
    points: Vec<DVec2>,
    // One table per receiver. Each row follows the same floor point order.
    expected: Vec<Vec<(f64, f64)>>,
}

#[derive(Default)]
pub(crate) struct Detections {
    positions: Vec<DVec2>,
    isolated: Vec<DVec2>,
}

struct Candidate {
    receiver: usize,
    strength: f64,
    best: usize,
    alternatives: Vec<(usize, f64)>,
}

impl Floor {
    pub fn new(
        origin: DVec2,
        size: DVec2,
        tx: DVec2,
        pairs: &[[DVec2; 2]],
        wavelength: f64,
    ) -> Self {
        let mut points = Vec::new();
        // Exclude the far walls, like the viewer's half-open occupancy grid.
        for y in 0..(size.y / GRID_M).ceil() as usize {
            for x in 0..(size.x / GRID_M).ceil() as usize {
                points.push(origin + DVec2::new(x as f64, y as f64) * GRID_M);
            }
        }

        let expected = pairs
            .iter()
            .map(|[a, b]| {
                points
                    .iter()
                    .map(|point| {
                        let first = point.distance(*a);
                        let second = point.distance(*b);
                        let length = point.distance(tx) + (first + second) / 2.0;
                        // A longer journey to antenna 1 makes its phase lag behind 0.
                        let phase = TAU * (first - second) / wavelength;
                        (length, phase)
                    })
                    .collect()
            })
            .collect();
        Self { points, expected }
    }

    // Keep plausible mirror solutions while updating this receiver's cost at every point.
    fn candidate(&self, receiver: usize, path: &Echo, best: &mut [f64]) -> Option<Candidate> {
        let mut costs = Vec::with_capacity(self.points.len());
        let mut minimum = 1.0;
        let mut closest = 0;
        for (i, &(length, phase)) in self.expected[receiver].iter().enumerate() {
            let dl = (length - path.length_m) / LENGTH_TOLERANCE_M;
            let difference = (phase - path.phase_rad).abs();
            let wrapped = if difference > PI {
                TAU - difference
            } else {
                difference
            };
            let dp = wrapped / PHASE_TOLERANCE_RAD;
            let cost = dl * dl + dp * dp;
            best[i] = best[i].min(cost);
            if cost < minimum {
                minimum = cost;
                closest = i;
            }
            costs.push(cost);
        }
        if minimum >= 1.0 {
            return None;
        }
        let limit = (minimum + (GRID_M / LENGTH_TOLERANCE_M).powi(2)).min(1.0);
        Some(Candidate {
            receiver,
            strength: path.strength,
            best: closest,
            alternatives: costs
                .into_iter()
                .enumerate()
                .filter(|&(_, c)| c < limit)
                .collect(),
        })
    }

    pub fn locate(&self, links: &[Option<Vec<Echo>>]) -> Detections {
        // Cap a receiver's cost at one, so missing evidence cannot veto a point.
        let mut best = vec![vec![1.0_f64; self.points.len()]; links.len()];
        let mut choices = Vec::new();
        for (receiver, paths) in links.iter().enumerate() {
            let Some(paths) = paths else { continue };
            for path in paths {
                if let Some(candidate) = self.candidate(receiver, path, &mut best[receiver]) {
                    choices.push(candidate);
                }
            }
        }

        choices.sort_by(|a, b| b.strength.total_cmp(&a.strength));
        let mut groups: Vec<Vec<(usize, DVec2)>> = Vec::new();
        for candidate in choices {
            let receiver = candidate.receiver;
            let mut point = self.points[candidate.best];
            // Ask the other receivers only when the alternatives form distinct groups.
            if candidate
                .alternatives
                .iter()
                .any(|&(i, _)| self.points[i].distance(point) >= CLUSTER_M)
            {
                let mut lowest = f64::INFINITY;
                for (i, cost) in candidate.alternatives {
                    let other: f64 = best
                        .iter()
                        .enumerate()
                        .filter(|&(r, _)| r != receiver)
                        .map(|(_, costs)| costs[i])
                        .sum();
                    if cost + other < lowest {
                        lowest = cost + other;
                        point = self.points[i];
                    }
                }
            }

            let nearest = groups
                .iter_mut()
                .map(|group| (centre(group).distance(point), group))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match nearest {
                Some((distance, group)) if distance < CLUSTER_M => {
                    // The strongest echo has already voted for this receiver.
                    if !group.iter().any(|&(id, _)| id == receiver) {
                        group.push((receiver, point));
                    }
                }
                _ => groups.push(vec![(receiver, point)]),
            }
        }

        let mut detections = Detections::default();
        for group in groups {
            // A dropout must never silently turn a multi-receiver setup into a single one.
            if group.len() == 1 && links.len() > 1 {
                detections.isolated.push(centre(&group));
            } else {
                detections.positions.push(centre(&group));
            }
        }
        detections
    }
}

/// Coordinate-wise median limits the pull of a poorly placed receiver.
fn centre(group: &[(usize, DVec2)]) -> DVec2 {
    match group {
        [(_, a)] => *a,
        [(_, a), (_, b)] => (*a + *b) / 2.0,
        _ => {
            let median = |axis: usize| {
                let mut values: Vec<_> = group.iter().map(|(_, p)| p[axis]).collect();
                values.sort_by(f64::total_cmp);
                (values[(values.len() - 1) / 2] + values[values.len() / 2]) / 2.0
            };
            DVec2::new(median(0), median(1))
        }
    }
}

#[cfg(test)]
mod tests;
