# ADR 0009: Fit moving echoes to windows of complex CSI

## Status

Accepted. Supersedes the localisation decision in [ADR 0007](0007-dsp-observation-estimator.md) (DSP observation estimator). The viewer ADR with the same number is unrelated.

## Date

2026-12-31

## Context

One receiver can hear several moving reflections at once. A single bearing discards the ambiguity of an antenna pair. Detrending phase across frequencies removes the delay information we need to estimate distance.

## Decision

We will use the Python mD-Track 3D prototype as the numerical reference for `cc-middleman`. Each receiver uses two ordered antennas on one clock. We will subtract the complex mean for each antenna and tone, fit and subtract one moving echo at a time and refine earlier fits. Stop at a weak peak or six echoes.

The three dimensions are travel time, arrival direction and Doppler. Each echo carries total path length averaged over both antennas, relative phase, signed Doppler and gain magnitude. Complex gain stays inside the fit. We will use `num-complex` for arithmetic and precompute the delay and Doppler waves once per run.

## Consequences

No phase unwrapping, linear detrending or amplitude filters precede this fit. Stationary signals fade with the background. The estimator assumes regular packet timing and a calibrated phase reference within each pair. Hardware validation remains open.

## Alternatives considered

Keeping a single path would hide simultaneous walkers. A full search across all three dimensions would do more work per window. The prototype alternates smaller searches and gives us a direct comparison on identical CSI.
