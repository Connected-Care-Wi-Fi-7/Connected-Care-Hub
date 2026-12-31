# Tracking

`cc_mapping::Tracker` turns each frame's detections (occupancy centroids) into `cc-core` `Track`s whose IDs mean "the same person" from frame to frame (#120, FR-09 multi-occupant trajectory tracking). It does not separate people from CSI; that is #24. It does not hold someone who stops moving; that is #118.

## How it works

Each frame, in capture order:

1. Tracks not measured for longer than `max_gap_ms` expire.
2. Detections are matched to the remaining tracks closest pair first, if the pair is within `gate_m` of the track's last position. Distance is on the floor only (x and y), because the planar mapper does not estimate height.
3. Each detection left over starts a new track. IDs start at 1, go up by one and are never reused in a run.
4. Every live track is output in ID order. A measured track has the frame's timestamp. A track in a gap is output at its last measured position with the timestamp of that measurement, so a consumer can tell it is held.

The real stages (`spawn_real_stages`) pass every centroid through the tracker. Settings go in an optional `[real_stages.tracker]` table:

| Key | Default | Meaning |
| --- | --- | --- |
| `gate_m` | `1.0` | Furthest a detection can be from a track's last position and still continue it, in metres. |
| `max_gap_ms` | `1000` | How long a track is held at its last position without a detection before it expires. |

A gate that is not positive and finite stops the pipeline from starting.

## Limits

- **People closer than the gate.** Two people within 1 m of each other can swap IDs, because matching uses position only.
- **Gaps over 1 s.** A gap longer than `max_gap_ms` gives the person a new ID, and a new colour in the viewer. Long walk's 2.1 s Doppler blind spot does this until #118 holds stationary tracks.
- **Fixed gate.** The gate does not grow during a gap. Someone moving faster than about 1 m/s through a full 1 s gap can land outside it and get a new ID.
- **Held tracks reach every consumer.** For up to 1 s after the last detection, the fall classifier and alert rules see the held track. A zone rule can stay active for up to 1 s after the person has left.
- **Stray centroids.** A spurious centroid more than 1 m from every track starts a short-lived extra track.

On `walk.toml` the single occupant keeps ID 1 throughout (simulator-verified).
