# End-to-end demo

The demo runs every merged stage on simulated CSI, with no hardware and no network:

```text
cc-sim (two-receiver layout, 200 Hz) --> cc-middleman (mD-Track 3D + floor search + Kalman/Hungarian tracker)
    --> cc-fall threshold stub --> cc-alerts rules --> log file and retrying dashboard sink --> viewer
```

All results here are **simulator-verified**. None are hardware-verified.

## Run it

```sh
cargo run -p cc-viewer -- --pipeline config/demo.example.toml
```

The config runs the 18-second walk in `config/space.example.toml` with the two-receiver layout in `crates/cc-sim/layouts/two-receivers.toml`, the antenna wiring in `crates/cc-middleman/hardware.toml`, and the zones in `config/alerts.example.toml`. Log paths are relative to the config file. `config/demo.example.toml` sets `../logs/`, so the demo writes alerts to the repository's `logs/alerts.jsonl`, and alerts the dashboard did not confirm after the retries go to `logs/undelivered.jsonl`. A `[real_stages]` table without `alert_log` or `undelivered_log` writes to `logs/` next to its config file. Example scenes chosen from **View → Scenario** write to `logs/` under the directory the viewer was started from. The `logs/` directory is git-ignored.

Without the viewer, `cargo run -p cc-pipeline -- config/demo.example.toml` runs the same stages unpaced and prints the alerts, the latency table, the multi-occupant tracking score, and the mean and 95th-percentile floor error against the scripted scene. Use `config/middleman.example.toml` for the headless two-occupant run. All figures are simulator-verified.

## What each scene shows

Use **View → Scenario** in the viewer. The example scenes run through the real stages by default. Untick **Estimate positions** in the same menu to replay their scripted positions instead; the running example restarts in the new mode.

| Scene | What to look for |
| --- | --- |
| Walk, Long walk | Find **Router** at (0, 0) m, **rx1** at (3, 0) m and **rx2** at (0, 2.5) m. Compare the estimated track with the scripted ring and `Mean floor error` in Current information. Long walk raises zone-entry cards as the occupant crosses into Bed and Doorway. |
| Fall | A possible-fall card in the alert rail, once. The card comes from the scripted height fed to the temporary fall stub, not from CSI (see limits). |
| Sit down | The track coasts briefly (`Track N · predicted`) and retires while the occupant is still (see limits). |
| Two occupants | Both walkers are tracked simultaneously with separate stable IDs. |
| Random walk | A minute of generated walking; the estimate follows the scripted ring around the room. |
| Walk, stop, walk | The track coasts briefly when the occupant stops, retires during the 30 s stop, and acquires a new ID when walking resumes (see limits). |
| One still, one walking | Only the moving occupant is tracked; the stationary occupant fades into the static background (see limits). |

In **Engineering** mode, telemetry adds the latest and mean time of each stage (with mD-Track echo extraction under `dsp` and floor localisation + tracking under `mapping`) and the per-receiver echo counts.

## Panels and their sources

| Panel or layer | Crate | Issue | Area lead |
| --- | --- | --- | --- |
| Simulated CSI, two-receiver layout | `cc-sim` | #69, #85 | Daniel Harrington |
| Windowed mD-Track 3D echo extraction, floor localisation, Kalman/Hungarian tracker, room space config | `cc-middleman` | #141 | Ben Dalton |
| Possible-fall card (from the scripted height, not CSI) | `cc-fall` threshold classifier | #74 | Matej Pechoucek |
| Zones, zone-entry and fall alerts, alert log, retries | `cc-alerts` | #28, #42 | Magizh Umashankar |
| Stage latency, wiring | `cc-pipeline` | #104 | Matej Pechoucek |
| Plan, rail and panels | `apps/viewer` | #79, #80 | Magizh Umashankar |

## Known limits

- **Stationary occupants.** mD-Track subtracts the per-window complex mean, so a person who stands or sits still fades into the static background. Tracking a person after they stop moving is tracked in #118.
- **Brief gaps and coasting.** When a confirmed track misses detections (for example during a short Doppler blind spot or as someone stops), the Kalman tracker coasts it with damped velocity for up to 450 ms, labelled `Track N · predicted` in the viewer. Predicted tracks are excluded from zone-entry alerts and occupancy cells.
- **Scripted height.** `cc-middleman` estimates 2D floor coordinates only (`height unknown` when `fall_classifier = "fake"`). When `fall_classifier = "threshold"` is enabled in `config/demo.example.toml`, each estimated track borrows half the nearest scripted occupant's body height (simulator-only) so the temporary threshold fall stub still sees the scripted drop. Fall alerts in the demo therefore come from the scripted height, not from CSI, and the demo does not show FR-03 (fall detection classifier) end to end. Current information says "Simulator-verified · height: scripted".
- **Warm-up and confirmation.** `cc-middleman` fills a 25-packet window (125 ms at 200 Hz, 60 ms midpoint delay) and requires three consecutive multi-receiver hits before publishing a new track ID.
- **Retries hold the alerts stage.** With the alert panel collapsed, each alert is retried (3 attempts, 50 ms apart in `config/alerts.example.toml`) before it goes to the undelivered log, so that frame's end-to-end time grows by about 100 ms. A slow window can add the 100 ms confirmation timeout to each attempt.
- **200 Hz capture.** At 200 Hz, `cc-middleman` emits an update every 10 packets (20 Hz). The viewer displays each update in order as it arrives.
