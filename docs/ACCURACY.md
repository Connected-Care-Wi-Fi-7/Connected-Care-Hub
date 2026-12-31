# Localisation evaluation

Run from the repository root with the real processing stages on simulated CSI.
Use a fresh output directory for each run. The runner creates the directory and
refuses to overwrite either CSV. CSV files and the alert and undelivered logs
must all have distinct destinations. The runner stages the files in the output
directory and publishes them using hard links, so use a filesystem that supports
hard links. It publishes `summary.csv` last. Only use a run when both files are
present and the command succeeded. An ordinary error cleans up temporary files
and allows a retry. A forced process termination can leave a staging directory
or a lone `samples.csv`. Use a new directory in that case. Omit `--csv` for terminal output only.

```sh
cargo run -p cc-pipeline -- config/demo.example.toml --csv data/accuracy/baseline
cargo run -p cc-pipeline -- config/demo.example.toml --thresholds 0.03,0.05,0.1,1 --csv data/accuracy/fine
cargo run -p cc-pipeline -- config/demo.example.toml --multi --csv data/accuracy/multi
```

To change the scene, edit `ground_truth.scene` in a local copy of the demo
config in the same directory. Keep the scene, radio layout, seeds and frame rate
fixed when comparing implementations. Record any `--frames` limit. A partial
walk can have very different coverage from a full walk.

## Reading the exports

- `summary.csv` has one row per run. It records the scene and config filenames,
  mode, mapper, occupant and frame counts, noise seed, sample rate, radio channel,
  tone sampling, antenna geometry, room dimensions and origin, voxel size,
  noise and attenuation settings, and accuracy and reliability statistics.
  `route_seeds` lists every generated path as `occupant_id:seed` separated by
  semicolons. `route_seed` retains the first seed for compatibility. Keyframe-only
  scenes leave both blank. The `trajectory_id` is a stable FNV-1a label over the
  duration, occupant IDs and resolved keyframes. Keep the original scene and
  configuration with the source revision to reproduce a run.
- `samples.csv` has one row per expected occupant per capture. It records the
  frame, nanosecond capture time, occupant ID, scripted and estimated XYZ
  positions in metres, warm-up and match flags, track ID, height source, signed
  XY differences (estimate minus truth) and horizontal distance. Missing
  estimates have blank estimate and error fields. Keep the pair of files together.
- `reflector_height_m` is the assumed height used in the mapper geometry.
  `height_source` records where the output track height came from, based on
  frame diagnostics. It is unavailable without frames and mixed if sources
  change. The current demo supplies scripted height, so independent 3D accuracy
  is unavailable.
  Mean, median, population SD, RMSE, nearest-rank P95, maximum and signed
  bias use matched observations only.
- Each inclusive limit defaults to one of 0.25, 0.5, 0.75, 1, 1.5 and 2 metres.
  `--thresholds` replaces the list with distinct finite non-negative distances.
  `within_1m_matched_pct` divides successes by matches. `within_1m_overall_pct`
  divides the same count by all expected observations. Undefined percentages
  are blank in CSV and shown as N/A in the terminal. One metre is a reference.
- Coverage and loss include the first two captures. The longest dropout excludes
  warm-up and counts consecutive missed captures per occupant at the configured
  rate. Multi-occupant diagnostics use greedy one-to-one XY matching at each
  timestamp. The current mapper emits at most one estimate per frame.

## Evaluation template

Copy this section for each comparison in FR-07 (Feasibility & Performance Evaluation Report).

| Run detail | Baseline | Candidate |
| --- | --- | --- |
| Revision, command and CSV directory | | |
| Scene, seeds, rate and frames | | |
| Geometry, reflector height and changed settings | | |
| Expected, matched and missing | | |
| Coverage, loss and longest dropout (s) | | |
| Mean, median, SD, RMSE, P95 and maximum (m) | | |
| Signed X and Y bias (m) | | |
| Distance limit (m), matched and overall percentages | | |

**Verification** — simulator-verified. Record changes in error alongside changes
in coverage. Identify where gaps occur in the trajectory and whether a gain
in matched accuracy coincides with more misses. Keep multi-occupant diagnostics
separate from the baseline.

The simulator and mapper share geometric assumptions. These results describe
simulated conditions only. Hardware calibration, interference, multipath and
real movement can change both error and detection coverage.

## Regression checks

`cargo test -p cc-pipeline --test binary evaluation::` runs the CLI checks.
The following simulator-verified reference values use full scenes, the demo
layout, seed 42 and 200 Hz. Each cell gives the observed value followed by
the regression limit in parentheses.

| Scene | Coverage % (minimum) | RMSE m (maximum) | Longest dropout s (maximum) |
| --- | ---: | ---: | ---: |
| walk | 79.38 (78) | 0.0451 (0.050) | 0.740 (0.85) |
| viewer-walk | 56.61 (55) | 0.0272 (0.030) | 2.085 (2.3) |
| walk-stop-walk | 42.39 (41) | 0.0415 (0.046) | 30.435 (31) |
| random-walk | 81.98 (80) | 0.0389 (0.043) | 2.810 (3.1) |

These engineering tolerances allow roughly 1–2 percentage points of coverage
variation, around 10% RMSE variation and a small gap allowance per scene.
They flag changes for investigation and do not establish product acceptance
targets. When the algorithm changes, compare both CSVs before revising limits.

The tests also check the effective benchmark settings. Changing a seed, geometry
or radio setting requires reviewing the comparison conditions. The limits are
provisional engineering choices. Compare macOS and Linux CI results before
attributing differences to floating-point variation. If an algorithm improves
coverage at the expense of positional error, review the trade-off explicitly
and record the rationale for any new baseline.
