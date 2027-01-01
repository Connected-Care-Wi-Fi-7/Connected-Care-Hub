# ADR 0008: Isolate windowed localisation in cc-middleman

## Status

Proposed. Supersedes ADR 0006 for the new localisation path on acceptance. The existing demo keeps its original format.

## Date

2026-12-31

## Context

A receiver supplies one CSI frame at a time. An estimate needs a history from several receivers. The existing processed frame carries a bearing chosen for one side of an antenna pair and refers to one capture. The threshold fall stub uses a scripted height in the old demo.

## Decision

We will keep the input adapter, hardware configuration, mD-Track, localisation, tracker and output adapter together in a headless crate. We will retain the existing cc-core source, session, track and occupancy contracts at its ends. Internal windows and echo estimates stay in cc-middleman. The pipeline connects the streams, grid, simulator comparison and alert sink. Only the viewer depends on Bevy.

We will bind each stream by receiver ID, then map the two antenna indices using one wiring TOML. The simulator remains authoritative for its radio geometry. Comments in the wiring file show the example coordinates without creating a second set of active values.

At 200 Hz we will use 25 packets every 10 captures. Pending means wait. A gap invalidates the affected receiver's window. A complete window can contain zero echoes. Each completed window replaces the entire display at its midpoint. We will label predictions and use only measurements for zone alerts.

## Consequences

A 60 ms window delay precedes computation. Ground truth may be compared only after tracking at the same midpoint. The estimated path has unknown height and cannot run the height-drop stub. Scripted replay remains available for fall demonstrations. A future classifier input needs agreement with the collaborator and Platform & Integration review before changing cc-core.

This keeps ADR 0001's headless dependency rule. ADRs 0002 and 0003 are proposals. The session clock and CSI ordering carry over. The new path has no per-capture ProcessedFrame. ADRs 0009 and 0010 cover the numerical choices.

## Alternatives considered

Extending ProcessedFrame would conflate packet and estimate times. Feeding each packet through the old chain would add processing without producing an input the new estimator needs. Moving shared contracts into cc-core now would expose an experimental interface to every stage.
