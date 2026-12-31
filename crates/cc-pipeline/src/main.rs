//! Headless runner: `cc-pipeline <plugins.toml> [--frames N] [--multi]`.
//!
//! Runs with fake stages by default and supports scripted occupancy with simulated CSI.
#![forbid(unsafe_code)]

mod cli;
mod evaluation;

use cli::{Args, parse_args};

use anyhow::{Context, Result};
use cc_core::{AlertKind, Track};

use cc_pipeline::{
    FakeAlertSink, FakeOptions, PipelineOptions, PipelineOutput, build_stages,
    load_pipeline_config, real_stage_source, spawn, spawn_ground_truth, spawn_real_stages,
};
use cc_sim::SimulatedSource;

fn main() -> Result<()> {
    let Args {
        path,
        frames,
        multi,
    } = parse_args(std::env::args().skip(1))?;
    let (config, mut ground_truth) = load_pipeline_config(&path)?;
    if multi {
        let inputs = ground_truth
            .as_mut()
            .filter(|inputs| inputs.real_stages.is_some())
            .context(
                "--multi requires simulated CSI with real stages (config/demo.example.toml)",
            )?;
        if inputs.scene.occupants().len() < 2 {
            inputs.scene_path = "two-occupants.toml".into();
            inputs.scene =
                cc_sim::Scene::from_toml(include_str!("../../cc-sim/scenes/two-occupants.toml"))?;
        }
    }
    if let Some(inputs) = &ground_truth
        && inputs.real_stages.is_some()
    {
        match inputs.scene.occupants().len() {
            0 => println!("Empty scene: no expected occupants"),
            1 => println!("Single-occupant accuracy baseline"),
            n => println!(
                "Multi-occupant diagnostic ({n} occupants, excluded from baseline): at most one estimate per frame"
            ),
        }
    }
    let mut fakes = FakeOptions::default();
    if let Some(frames) = frames {
        fakes.frame_count = frames;
    }
    let mut run = ground_truth
        .as_ref()
        .filter(|i| i.real_stages.is_some())
        .map(|i| evaluation::Run::new(&path, i))
        .transpose()?;
    let ((pipeline, outputs), verification) = match ground_truth {
        Some(mut inputs) => match inputs.real_stages.take() {
            Some(real) => {
                let source = real_stage_source(
                    inputs.scene,
                    inputs.frame_rate_hz,
                    inputs.seed,
                    &real.layout,
                )?
                .with_frame_limit(frames);
                // The alert log records every alert; the console prints them below.
                let sink = Box::new(FakeAlertSink::new());
                (
                    spawn_real_stages(&config, &fakes, source, &inputs.space, &real, sink, None)?,
                    "Real cc-dsp, cc-mapping and cc-alerts stages on simulated CSI: every figure is simulator-verified, not hardware-verified. Latency is measured during unpaced replay and does not represent a real-time run.",
                )
            }
            None => {
                let source = SimulatedSource::new(inputs.scene, inputs.frame_rate_hz, inputs.seed)?
                    .with_frame_limit(frames);
                (
                    spawn_ground_truth(&config, &fakes, source, &inputs.space)?,
                    "Scripted occupancy is simulator-verified. Latency is measured during unpaced replay and does not represent a real-time run.",
                )
            }
        },
        None => (
            spawn(build_stages(&config, &fakes)?, PipelineOptions::default())?,
            "Stages are fakes: these figures are fake-verified, not hardware-verified.",
        ),
    };
    let mut errors = Vec::new();
    for output in outputs {
        if let PipelineOutput::Frame {
            tracks,
            diagnostics,
            ..
        } = &output
            && let [track] = tracks.as_slice()
            && diagnostics.estimated
        {
            if let Some(run) = &mut run {
                run.observe_height(diagnostics.height_source);
            }
            errors.extend(position_error(track, &diagnostics.ground_truth));
        }
        if let PipelineOutput::Alert(alert) = output {
            let kind = match alert.kind {
                AlertKind::PossibleFall => "possible fall",
                AlertKind::ZoneEntry => "zone entry",
            };
            let seconds = alert.timestamp as f64 / 1e9;
            println!("alert {}: {kind} at {seconds:.2} s", alert.id);
        }
    }
    let report = pipeline.join()?;
    println!();
    println!("{report}");
    if !errors.is_empty() {
        errors.sort_by(f64::total_cmp);
        let mean = errors.iter().sum::<f64>() / errors.len() as f64;
        let p95 = errors[(errors.len() * 95 / 100).min(errors.len() - 1)];
        println!(
            "position error to the nearest scripted occupant: mean {mean:.3} m, p95 {p95:.3} m over {} of {} frames with an estimate",
            errors.len(),
            report.frames
        );
    }
    if let Some(run) = run {
        run.print_settings();
    }
    println!("{verification}");
    Ok(())
}

/// Floor distance from an estimated track to the nearest scripted occupant.
fn position_error(track: &Track, scripted: &[Track]) -> Option<f64> {
    scripted
        .iter()
        .map(|truth| {
            (track.position.x - truth.position.x).hypot(track.position.y - truth.position.y)
        })
        .min_by(f64::total_cmp)
}
