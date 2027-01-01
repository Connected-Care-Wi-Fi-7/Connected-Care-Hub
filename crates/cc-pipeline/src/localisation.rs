//! Wire a simulator run to the selected estimator and existing alert delivery.

use std::{
    sync::{
        Arc,
        atomic::Ordering,
        mpsc::{Receiver, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

use cc_core::{AlertSink, CsiLayout, CsiTensor, FallClassifier, ProcessedFrame};
use cc_middleman::{Hardware, Poll, SpaceConfig, Update, VoxelGrid, build_planar_occupancy_frame};
use cc_sim::{Scene, SimulatedSource, recording::Pacing};

use crate::{
    FakeAuxSensor, FrameDiagnostics, HeightSource, IngestClock, MappingOutput, PipelineError,
    PipelineOutput, RealStagesInputs, RunningPipeline, Simulation, SpawnRealStagesError, Stage,
    StageError, StageTimings, StopHandle, alert_delivery,
    factory::budgeted_grid,
    ground_truth::scripted_tracks,
    pipeline::{Worker, start_threads},
    stages::{StageOutcome, Timed, run_alerts},
};

#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn(
    sim: Simulation,
    wiring: Hardware,
    space: &SpaceConfig,
    inputs: &RealStagesInputs,
    mut classifier: Option<Box<dyn FallClassifier>>,
    sink: Box<dyn AlertSink>,
    clock: Option<IngestClock>,
) -> Result<(RunningPipeline, Receiver<PipelineOutput>), SpawnRealStagesError> {
    let layout = &inputs.layout;
    let (grid, options) = budgeted_grid(space)?;
    let sources = SimulatedSource::from_layout(sim.scene, sim.rate_hz, sim.seed, layout)?;
    let scene = sources
        .values()
        .next()
        .ok_or(cc_middleman::Error::Invalid(
            "layout must define at least one receiver",
        ))?
        .shared_scene();
    let sources = sources
        .into_iter()
        .map(|(id, source)| {
            let stream = source
                .with_frame_limit(sim.frame_limit)
                .with_pacing(sim.pacing);
            (id, stream)
        })
        .collect();
    let antennas = layout
        .antenna_positions()
        .map(|(id, pair)| (id.to_owned(), pair))
        .collect();
    let mut middleman = wiring.connect(
        sources,
        sim.rate_hz,
        grid.occupancy(),
        layout.router(),
        antennas,
    )?;

    let mut rules = inputs.alerts.rules()?;
    let sink = alert_delivery(
        &inputs.alert_log,
        &inputs.undelivered_log,
        inputs.alerts.retry,
        sink,
    )?;
    let (tx, rx) = sync_channel(options.channel_capacity);
    let (out, outputs) = sync_channel(options.channel_capacity);
    let stop = StopHandle::default();
    let flag = Arc::clone(&stop.0);
    let empty_signals = CsiTensor::new(
        &CsiLayout {
            tx_count: 0,
            rx_count: 0,
            subcarrier_indices: Vec::new(),
        },
        Vec::new(),
    )
    .map_err(cc_middleman::Error::Invalid)?;
    let scripted_height = classifier.is_some();
    let localise: Worker = (
        Stage::Dsp,
        Box::new(move || {
            let mut outcome = StageOutcome::default();
            let mut seq = 0;
            let origin = Instant::now();
            while !flag.load(Ordering::Relaxed) {
                let started = Instant::now();
                let update = match middleman.poll().map_err(|e| PipelineError::Stage {
                    stage: Stage::Dsp,
                    source: StageError(Box::new(e)),
                })? {
                    Poll::Pending => {
                        thread::sleep(options.idle_poll);
                        continue;
                    }
                    Poll::Buffered => continue,
                    Poll::End => break,
                    Poll::Update(update) => update,
                };
                let time = update.frame.timestamp_ns;
                let mut timings = StageTimings {
                    dsp: update.extraction,
                    mapping: update.localisation,
                    ..Default::default()
                };
                // Live replay includes any backlog. Unpaced replay adds the
                // window delay to the cost of producing this update.
                let ingested_at = match sim.pacing {
                    Pacing::RealTime => origin + Duration::from_nanos(time),
                    Pacing::AsFastAsPossible => started - update.window_delay,
                };
                let mapped = snapshot(update, &scene, &grid, scripted_height)?;
                let events = if let Some(classifier) = classifier.as_mut() {
                    let classify_started = Instant::now();
                    // The temporary threshold fall stub inspects track heights only.
                    let frame = ProcessedFrame {
                        captured_at_ns: time,
                        signals: empty_signals.clone(),
                        motion_energy: None,
                        reflections: Vec::new(),
                    };
                    let events = classifier.classify(&frame, &mapped.tracks).map_err(|e| {
                        PipelineError::Stage {
                            stage: Stage::Classifier,
                            source: StageError(Box::new(e)),
                        }
                    })?;
                    timings.classifier = classify_started.elapsed();
                    events
                } else {
                    Vec::new()
                };
                outcome.latency.record(timings.dsp);
                outcome.mapping.record(timings.mapping);
                if tx
                    .send(Timed {
                        seq,
                        ingested_at,
                        timings,
                        item: (mapped, events),
                    })
                    .is_err()
                {
                    break;
                }
                seq += 1;
            }
            Ok(outcome)
        }),
    );
    let alerts: Worker = (
        Stage::Alerts,
        Box::new(move || {
            run_alerts(
                rx,
                out,
                Box::new(move |tracks, events| {
                    let mut alerts = rules.on_tracks(tracks);
                    alerts.extend(events.iter().map(|event| rules.on_fall(event)));
                    Ok(alerts)
                }),
                Box::new(FakeAuxSensor),
                sink,
                clock,
            )
        }),
    );
    Ok(start_threads(stop, [localise, alerts], outputs)?)
}

// Compare the finished tracks with the scene only after inference.
fn snapshot(
    update: Update,
    scene: &Scene,
    grid: &VoxelGrid,
    scripted_height: bool,
) -> Result<MappingOutput, PipelineError> {
    let time = update.frame.timestamp_ns;
    let scripted = scripted_tracks(scene, time).ok_or_else(|| PipelineError::Stage {
        stage: Stage::Mapping,
        source: StageError("estimate outside scene".into()),
    })?;
    let truth: Vec<_> = scripted.iter().map(|(track, _)| track.clone()).collect();
    let occupancy = update
        .frame
        .occupancy(|points, t| build_planar_occupancy_frame(grid, points, t));
    let (mut tracks, diagnostics) = update.into_view(&truth);
    if scripted_height {
        // Simulator-only bridge for the temporary threshold fall stub: borrow
        // half the nearest scripted occupant's height so the demo fall card
        // stays active until the collaborator's CSI fall model lands.
        for track in &mut tracks {
            let distance = |other: &cc_core::Track| {
                (other.position.x - track.position.x).hypot(other.position.y - track.position.y)
            };
            track.position.z = scripted
                .iter()
                .min_by(|(a, _), (b, _)| distance(a).total_cmp(&distance(b)))
                .map(|(_, height)| *height / 2.0);
        }
    }
    Ok(MappingOutput {
        occupancy,
        tracks,
        diagnostics: FrameDiagnostics {
            ground_truth: truth,
            height_source: if scripted_height {
                HeightSource::Scripted
            } else {
                HeightSource::Unknown
            },
            estimated: true,
            middleman: Some(diagnostics),
            ..Default::default()
        },
    })
}
