# Connected Care viewer

Run the native Bevy application from the repository root. Everything runs locally. The examples use synthetic data and their results are **simulator-verified**.

| Command | Input |
| --- | --- |
| `cargo run -p cc-viewer` | Continuous walking demo in `config/space.example.toml`. One track updates at 10 Hz, zone entries arrive every 5 s and possible falls every 17 s. The demo body is an upright cylinder 0.25 m in radius and 1.7 m tall, and every voxel it overlaps is occupied. |
| `cargo run -p cc-viewer -- path/to/space.toml` | Same demo in a different configured space. |
| `cargo run -p cc-viewer -- --pipeline config/ground-truth.example.toml` | The scripted walk through the local pipeline. Scene and space paths resolve relative to the pipeline file. This example uses a timer-based fake classifier, so the fall during walking is intentional. |
| `cargo run -p cc-viewer -- --ground-truth config/viewer-walk.example.toml` | The 18-second walk from #96. It pauses for one second, walks at a steady pace and stops at the centre of a cell. `--ground-truth` is another name for `--pipeline`. |
| `cargo run -p cc-viewer -- --pipeline config/demo.example.toml` | The end-to-end demo: simulated CSI through `cc-dsp`, the planar mapper, the threshold classifier and `cc-alerts`. See [DEMO.md](DEMO.md). |
| `cargo run -p cc-viewer -- --pipeline config/plugins.example.toml` | The headless runner's short fake session. An optional positional space chooses the viewport when the pipeline does not specify one. |
| `cargo run -p cc-viewer -- --layout crates/cc-sim/layouts/one-receiver.toml` | Overlay configured receivers alongside the space's access points. When the real stages run, the map and the Engineering details use the router and receiver from the active simulation layout instead. |

Scripted replay shows each capture once, at most one per render update, at the scene's capture rate. After a render stall it resumes in order instead of skipping captures, so the run can take longer than the scene. Ground-truth scenes use a floor at z = 0 m. A space that excludes that floor fails when the replay starts.

A completed pipeline leaves the final frame labelled **Replay complete** for inspection. A failed replay shows **Replay failed** in the header, with the reason on hover, and clears positions. An unexpected disconnect clears live positions and raises a technical alert. Restart the viewer for a new session. Alerts, and which ones were marked as seen, stay in memory only.

## Using the dashboard

The dashboard is the Room map layout (#113): the room in the centre, status tiles on the left and alerts on the right. Nothing is drawn over the room.

- **Care** hides latency, coordinates, radios, track numbers and occupied cells, and the viewer's own "High latency" and "Updates dropped" entries. **Engineering** shows them all, with tracks, radios and telemetry below the tiles. Both modes share the same session.
- Use **View → Scenario** to switch between the walking demo, the `--pipeline` file and the `cc-sim` example scenes (walk, long walk, sit down, fall, two occupants, random walk, walk-stop-walk, one still and one walking) without rebuilding or restarting. **Restart scenario** replays the current one. Each switch starts a new session: positions, trails, alerts and counters are cleared. The example scenes are built into the viewer and run in the room on screen through the real stages, with the demo layout and zones ([DEMO.md](DEMO.md)). Untick **Estimate positions** to replay their scripted positions instead, with the threshold fall classifier from `config/viewer-walk.example.toml`; the running example restarts. They were written for `config/space.example.toml`; an example that would leave a custom room is greyed out, and hovering it says why. Scripted replay also limits each grid to 4 MiB of cells, so a space the headless runner accepts may need a larger voxel size in the viewer.
- For a scene with a generated route (random walk, walk-stop-walk, one still and one walking), the View menu also shows the route **Seed** in a box, filled in with the seed the scene is running with. Type another whole number and press Enter or **Apply** to restart the scene with that walk, or press **New seed** to restart it with a random seed below 1,000,000. The box then shows the new seed, so you can note it down and type it again later to replay the same walk. The viewer remembers each scene's seed until it closes, and restarting or switching back keeps it; the scene files are not changed. Only the route seed changes: the CSI noise seed stays 42. The View menu stays open while you type or flip its toggles; choosing a scenario or **Restart scenario**, or clicking outside, closes it.
- **View → Appearance** switches between **Dark** (the default) and **Light**.
- The **2D | 3D** switch above the map changes between the top-down plan (the default) and the 3D room view. Both show the same session, layers and selection. See [3D room view](#3d-room-view) for its controls.
- Click a person or device on the map to focus it. Click again or double-click the map to fit the room. Scroll to zoom at the pointer and drag to pan. The layers menu toggles the labels, grid, trails and zones, and in Engineering also the occupied cells, scripted position ring and reflection ray. Occupied cells shade each floor cell with an occupied voxel at any height, clipped at the room edge. The expand button temporarily hides the tiles.

### Tiles

- The tiles show who is in the room, one tile per alert zone, and the last movement. Without a position they say "Unknown" or "No position now", never "Empty", because the estimate also loses a person who keeps still.
- Each zone has its own colour. The square on its tile is the key to the map. In 2D the zone's name is on the plan too. In 3D the name appears while the pointer is over the zone, or all the time when the tiles are hidden. The four colours repeat from the fifth zone.
- A zone with an open possible fall turns red and still says whether it is occupied, for example "Bed · Occupied" above "Possible fall".
- **Last movement** counts everyone in the room, not only the person seen first.

### Alerts

- The number of open alerts is above everything else. Its menu can mark all listed alerts except falls as seen. Alerts that Care hides stay open.
- **Possible fall** is a card with the place and how long ago it happened. **Dismiss for now** moves it into the list and leaves it open. **Mark as seen** closes that one event. It makes no claim about the person's condition. A fall alert has no zone of its own, so the place is the zone the person was in when the alert arrived. It is left out when the person was in no zone. #132 covers sending the zone with the alert.
- **Other alerts** take one row each. The ones marked as seen follow under "Earlier".
- **Not monitoring** appears when the feed is lost, with where and when a person was last seen. Ages use the viewer's own clock, so they keep counting after the session clock stops.

### Window sizes and saved choices

Below about 900 points wide, the tiles become a row above the room. Engineering gets a **Room | Details** switch instead. Text and panels grow by up to 30 % on larger windows.

The viewer remembers 2D or 3D, and dark or light, in `config/viewer-settings.toml`. Git ignores this file. A missing or invalid file gives 2D and dark. The path is relative to the folder the viewer runs in. If that folder has no `config/`, as when the macOS app is opened by double-clicking, the choices last until the app closes.

### 3D room view

The 3D view (#27) draws the configured room as a floor with a wireframe outline of its walls and ceiling. Access points (balls) and receivers (cubes) sit at their mounting height. Engineering shows these; Care hides them. Real-stage scenarios show their own router and receiver. Occupied voxels are translucent cubes in their own height layer. Each track is a person in its track colour: a ball for the head on a half pill for the body. It is twice as tall as the centroid height the source reports, from 0.4 m to 1.8 m, so someone sitting or lying is lower. Without a reported height it is 1.7 m tall. The size is a marker and not a measurement of the person. Its trail runs along the floor. A centroid without a track ID is the same shape in wireframe, in the person colour. When the real stages lose the reflection, the last measured position stays as the same person in the track colour whose opacity pulses, or holds at half with reduced motion, until the hold runs out. The layers menu applies to both views: **Grid** shows or hides the floor grid, **Occupied cells** the voxels, **Movement trails** the trails and **Labels** the labels. There is no scale bar in 3D. For real-stage feeds, **Scripted position** rings appear on the floor, **Zones** colours each alert zone on the floor, where a person standing in front of it covers it, and **Reflection ray** draws the latest reflection's bearing level with the receiver, out to the estimate or the room edge.

| Control | Action |
| --- | --- |
| Left-drag | Rotate around the point in the centre of the view. The camera stays above the floor. |
| Right-drag, middle-drag or Shift + left-drag | Pan. This also clears the selection. |
| Scroll, or **−** and **+** | Zoom. The readout between the buttons shows the zoom against the fitted view. |
| Double-click, or the fit button | Clear the selection and fit the whole room. |
| Hover a person, AP or receiver | Show its label and a ring, even with labels turned off. |
| Click a person, AP or receiver, or its row in the Engineering details | Select it. The view glides to keep it in the centre while it moves. Rotate and zoom keep the selection. Click again to deselect and fit the room. |

Zooming in far enough can put the camera inside the room. A zone with a corner behind the camera is then hidden with its name, rather than drawn wrongly; zoom out or rotate to see it again.

To try it, run `cargo run -p cc-viewer`, select **3D** above the map and watch the person walk in a circle. Use **View → Scenario → Two occupants** with **Estimate positions** unticked to see two tracks and their labels; the real stages estimate one person. Leave it ticked on **Fall** in Engineering to see the zones, the receiver and the reflection ray.

## Data flow and plugins

| Module | Responsibility |
| --- | --- |
| `fake_source.rs` | `FakeSourcePlugin` sends demo occupancy, tracks and unique alert IDs. |
| `scenario.rs` | `ScenarioPlugin` stops the current producer, clears the session and starts the scenario chosen in the View menu, with each example's route seed. |
| `pipeline_source.rs` | Loads the runner's configuration. Scripted replay starts `spawn_ground_truth` after the first render, with the simulator's real-time pacing. A worker consumes the ordered output and stops the pipeline on exit. |
| `bridge.rs` | `BridgePlugin` drains bounded state updates and a separate alert lane in PreUpdate. `LatestOccupancy`, `LatestTracks`, `LatestDiagnostics`, `StageLatency`, `BridgeStats` and `AlertReceived` are shared with the other plugins. |
| `dashboard_sink.rs` | `DashboardSink` waits on the producer thread for a matching display confirmation. For real stages the pipeline publishes to it directly, through `cc-alerts` retries. |
| `alert_log.rs`, `alarms.rs` | `AlertLogPlugin` keeps one bounded history, deduplicates retries, groups technical conditions and tracks acknowledgement separately from display. |
| `settings.rs` | `SettingsPlugin` loads the remembered view choices and saves every change. |
| `telemetry.rs` | `TelemetryPlugin` measures input frames independently of Bevy's render rate. |
| `scene.rs` | `ScenePlugin` owns room geometry, device positions and heights, tracks and display-only interpolation. |
| `room_view.rs` | `RoomViewPlugin` builds the 3D room and renders it into an image only while the 3D view is shown. The plan panel draws that image inside its own bounds, so menus and pop-ups stay on top. |
| `orbit.rs` | `Orbit` holds the 3D camera's focus, angles and distance. The plan steers it and uses its projection to place labels and click targets on the 3D markers. |
| `theme.rs` | `ThemePlugin` loads tokens and installs the fonts and egui style. |
| `ui/` | `UiPlugin` owns the camera and the egui pass. `room_map.rs`, `room_tiles.rs` and `room_alerts.rs` draw the dashboard, and the other modules the parts it uses, following [ADR 0004](adr/0004-viewer-ui-toolkit.md) and [ADR 0007](adr/0007-viewer-design-system.md). |

### Timing and delivery

For the walking demo, the bridge measures elapsed time from the session start plus each event's timestamp. Pipeline frames and their alerts share the frame's `ingested_at` instant. The dashboard measures through arrival at the bridge. The headless runner reports its own stage timings through the configured sink. The dashboard consumes the output separately. An unknown measurement displays a dash. Engineering shows dropped updates, current frame latency and the session's worst alert latency against the 250 ms target.

A full state queue counts skipped updates. Scripted replay waits for room instead, so it skips none. The demo allows 256 updates with at most 256 KiB of cell data per grid. The pipeline adapter queues four complete frames, each pairing tracks with occupancy. Scripted grids are limited to 4 MiB apiece to respect the combined 64 MiB cell budget. Alerts have their own unbounded channel. Each pass handles at most 1,024 items per lane.

The alert column lays out only visible rows of the 1,000-entry session history. Acknowledged entries are evicted first, then routine events before open falls. A retry of a retained ID keeps its acknowledgement. The sink succeeds only after a visible card title is drawn on a retained egui pass. A small window showing the Engineering details instead of the alerts fails immediately. A filtered or scrolled-out card cannot confirm delivery and the default timeout is 100 ms. In either case the alert is still logged.

### Coordinates and animation

Project coordinates are in metres with z up ([ADR 0002](adr/0002-shared-data-contracts.md)). The plan subtracts the configured origin, maps project x to screen right and project y to screen up, and clips the plan and its labels to the same central panel. The 3D view keeps those metres and uses Bevy's axes: project x is Bevy x, project y is Bevy −z and project z is Bevy y (up). Occupancy over time (#31) is not built, so the viewer shows no heatmap or heatmap scale.

A reactive window wakes for input and requests updates at approximately 60 Hz while focused and 30 Hz in the background. Track markers interpolate between measured positions without extrapolation. Long gaps, corrections and restarts reset the trail. Numeric positions, alarm timing and the session clock always use the source readings. Reduced motion disables interpolation and UI transitions and keeps urgent outlines steady.

When the real stages lose a reflection, the plan shows the last measured position as a faded marker labelled “No reflection” for up to 2.1 seconds. This covers the [Doppler blind spot](DEMO.md#known-limits) in Long walk. The marker does not count as a live track or contribute to occupied cells, position error, fall detection or alerts.

## Design system

The light colours are the theme defaults. They follow the blueprint palette from the Connected Care Figma page “Polished · 1920 × 1080”. Inter Regular and SemiBold ship under the SIL Open Font License in `apps/viewer/assets/fonts/`. The default egui fonts provide fallback glyphs. Live telemetry uses monospace with units. The dark colours are fixed in `Theme::dashboard`, which also makes the corners larger and scales the sizes to the window.

### Tokens

| Group | Tokens | Used for |
| --- | --- | --- |
| `surface` | `canvas`, `panel`, `raised`, `shadow` | Map background, panels and the room floor, hovered and nested areas, shadow base |
| `line` | `subtle`, `strong` | Hairlines and the voxel grid, room outline |
| `text` | `primary`, `muted`, `on_accent` | Body text, labels, text on filled buttons |
| `accent` | `selection`, `tint`, `soft` | Buttons, selections and pressed states |
| `marker` | `access_point`, `receiver`, `person` | Map markers |
| `alarm` | `high`, `high_soft`, `high_line`, `medium`, `low` | Alarm priorities |
| `status` | `ok`, `warning` | Healthy and degraded conditions |
| `size` | `body`, `spacing`, `radius`, `left_panel_width`, `right_panel_width` | Type scale (13 / 14 / 16 / 20 at body 14), 4-point spacing grid, corners, panel widths |
| `behaviour` | `flash_hz`, `reduced_motion`, `motion_ms`, `trail_frames`, `grid_every` | Alarm flashing, track trails, voxel grid density |

Track colours come from the Okabe–Ito palette by track ID (`theme::track_colour`). Zone colours come from their order in the config (`Theme::zone_colour`), with a set for each palette. None is red, which means a possible fall. There is no heatmap colour scale yet: the occupancy heatmap (#31) adds its colour scale, token and legend together with the layer that uses them.

### Rules

- Add colours only in `theme.rs`. The workspace `clippy.toml` disallows raw egui and Bevy colour constructors elsewhere.
- Check normal text at 4.5:1 and meaningful icons and marker outlines at 3:1. `Theme::contrast_checks` supplies the tests and live contrast checks. Each priority has its own icon, and each alert says what happened in words. Controls target at least 24 × 24 logical points.
- Use the shared typography, spacing, radius, shadow and motion helpers. The default body is 14 points, spacing unit 8, radius 8 and preferred side widths 320. Smaller screens reserve space for the map.

| Priority | Trigger | Appearance |
| --- | --- | --- |
| High | Possible fall | Red warning triangle on a card at the top of the alerts. The outline flashes at 2 Hz by default, capped at 3 Hz until it is marked as seen. |
| Medium | Zone entry | Blue entry icon and a steady row. |
| Low | Disconnect, dropped updates or latency over 250 ms | Information icon and descriptive text. Repeated drops are grouped. |

The priority scheme takes inspiration from IEC 60601-1-8. No medical certification is claimed.

### Local theme and F12

A missing `config/viewer-theme.toml` uses the defaults. A partial file overrides only its supplied values. Unknown tokens, invalid colours or out-of-range values restore the defaults and show **Theme file invalid** in the header. Hover for the reason or click to open tuning.

```toml
[behaviour]
reduced_motion = true
trail_frames = 20
```

Press **F12** or choose **View → Theme tuning**. Edits preview immediately. Colour edits show in the Light appearance only, because the dark colours are fixed. **Save** writes only the ignored local TOML file. **Reload** reads it back. **Figma defaults** restores the built-in values in memory. #133 covers replacing this window with text size and spacing presets.

## Adding a panel

1. Implement the panel in `apps/viewer/src/ui/<panel>.rs`. Read bridge resources and the shared `Theme`. Keep input and blocking work outside the UI pass.
2. Give it space in `ui::room_map::show`, for both the normal and the small layout. Decide whether Care needs it or only Engineering. Give scrolling views and actions stable IDs.
3. Add a headless interaction test in `ui/room_map_tests.rs`. Check keyboard operation, reduced motion, long labels and the 640 × 480 window as well as the normal size.
