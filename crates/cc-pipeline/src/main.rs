//! Headless runner: `cc-pipeline <plugins.toml> [--frames N] [--multi] [--thresholds M,M,...] [--csv DIR]`.
//!
//! Runs with fake stages by default and supports scripted occupancy with simulated CSI.
#![forbid(unsafe_code)]

mod cli;
mod evaluation;

use cli::{Args, parse_args};
use evaluation::{Export, Run};

use anyhow::{Context, Result, bail};
use cc_core::AlertKind;
use cc_pipeline::accuracy::{DEFAULT_THRESHOLDS, Evaluation, compare_frame};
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
        thresholds,
        csv,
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
        .map(|i| Run::new(&path, i))
        .transpose()?;
    if run.is_none() && (csv.is_some() || thresholds.is_some()) {
        bail!("accuracy options require simulated CSI with real stages (config/demo.example.toml)");
    }
    if let Some(real) = ground_truth.as_ref().and_then(|i| i.real_stages.as_ref()) {
        evaluation::validate_outputs([&real.alert_log, &real.undelivered_log], csv.as_deref())?;
    }
    let mut export = csv.as_deref().map(Export::create).transpose()?;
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
    let mut evaluation = Evaluation::default();
    for output in outputs {
        if let PipelineOutput::Frame {
            seq,
            tracks,
            diagnostics,
            ..
        } = &output
            && diagnostics.estimated
        {
            if let Some(run) = &mut run {
                run.observe_height(diagnostics.height_source);
            }
            let rows = compare_frame(&diagnostics.ground_truth, tracks);
            let warmup = *seq < cc_dsp::Pipeline::REFLECTION_WARMUP_FRAMES as u64;
            evaluation.record(&rows, warmup);
            if let Some(writer) = &mut export {
                writer.record(*seq, warmup, diagnostics.height_source, &rows)?;
            }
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
    if let Some(run) = run {
        let result = evaluation.finish(thresholds.as_deref().unwrap_or(DEFAULT_THRESHOLDS))?;
        run.print(&result);
        if let Some(writer) = export {
            writer.finish(&run, report.frames, &result)?;
        }
    }
    println!("{verification}");
    Ok(())
}
