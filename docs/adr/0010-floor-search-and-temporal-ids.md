# ADR 0010: Resolve mirrored floor positions and track motion over time

## Status

Accepted

## Date

2026-12-31

## Context

A pair of antennas can see the same relative phase from either side of its axis. Several echoes may also belong to the same walker. The viewer needs a stable temporary ID and a way to tell a new measurement from a prediction.

## Decision

We will score a 5 cm floor grid by total path length and wrapped phase error. Other receivers help resolve distant alternatives. Group positions less than 35 cm apart, keep the strongest vote from each receiver per group and take the median along each axis. We will use the existing workspace dependency tree's `glam` for two-dimensional vector arithmetic.

We will predict each track with a constant-velocity Kalman filter and minimise the total gated assignment cost. Each detection can correct one track. In multi-receiver sessions two receivers must agree for three consecutive estimates before publication. A single vote within 30 cm may correct an unmatched confirmed track. Retire unsupported predictions at 450 ms. IDs are local to the run and never recycled.

## Consequences

The first two hits are misses for coverage reporting. A long stop can lose an ID (tracked in #118). Close walkers can merge or switch IDs. The grid is independent of the viewer voxel size. Height remains unknown, so this does not establish FR-02 (3D RF spatial coordinate mapping).

## Alternatives considered

Choosing a half-plane at setup can exclude the correct position. Greedy nearest-neighbour assignment can use a detection needed by a second walker. We will use rectangular Hungarian assignment with a missed-match cost equal to the gate, avoiding the prototype's combinatorial search for the same objective.
