//! `cc-middleman` and `cc-alerts` run end to end on the simulator.
//! Every figure here is simulator-verified.

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

use cc_alerts::AlertsConfig;
use cc_core::{Alert, AlertKind, PluginConfig};
use cc_middleman::{Hardware, SpaceConfig};
use cc_pipeline::{
    FakeAlertSink, FakeOptions, HeightSource, PipelineOutput, RealStagesInputs, Simulation,
    parse_pipeline_config, spawn_ground_truth,
};
use cc_sim::{RadioLayout, Scene, SimulatedSource};

fn repo(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

fn demo_plugins() -> PluginConfig {
    parse_pipeline_config(include_str!("../../../config/demo.example.toml"))
        .unwrap()
        .0
}

fn scripted_plugins() -> PluginConfig {
    parse_pipeline_config(include_str!("../../../config/viewer-walk.example.toml"))
        .unwrap()
        .0
}

fn possible_falls(alerts: &[Alert]) -> usize {
    alerts
        .iter()
        .filter(|a| matches!(a.kind, AlertKind::PossibleFall))
        .count()
}

/// Replays a scene's scripted positions at 200 Hz and returns its alerts.
fn run_scripted(scene: &str) -> Vec<Alert> {
    let scene = Scene::load(repo(&format!("crates/cc-sim/scenes/{scene}.toml"))).unwrap();
    let (pipeline, outputs) = spawn_ground_truth(
        &scripted_plugins(),
        &FakeOptions::default(),
        SimulatedSource::new(scene, 200, 42).unwrap(),
        &SpaceConfig::load(repo("config/space.example.toml")).unwrap(),
    )
    .unwrap();
    let alerts = outputs
        .into_iter()
        .filter_map(|output| match output {
            PipelineOutput::Alert(alert) => Some(alert),
            PipelineOutput::Frame { .. } => None,
        })
        .collect();
    pipeline.join().unwrap();
    alerts
}

/// Runs a scene at 200 Hz through `cc-middleman` and returns its frames,
/// alerts and the number of lines in the alert log.
fn run(scene: &str) -> (Vec<PipelineOutput>, Vec<Alert>, usize) {
    static RUN: AtomicUsize = AtomicUsize::new(0);
    let run = RUN.fetch_add(1, Ordering::Relaxed);
    let logs = std::env::temp_dir().join(format!("cc-pipeline-real-{}-{run}", std::process::id()));
    let _ = fs::remove_dir_all(&logs);
    let inputs = RealStagesInputs {
        middleman: Hardware::load(&repo("crates/cc-middleman/hardware.toml")).unwrap(),
        layout: RadioLayout::load(repo("crates/cc-sim/layouts/two-receivers.toml")).unwrap(),
        alerts: AlertsConfig::load(repo("config/alerts.example.toml")).unwrap(),
        alert_log: logs.join("alerts.jsonl"),
        undelivered_log: logs.join("undelivered.jsonl"),
    };
    let scene_path = repo(&format!("crates/cc-sim/scenes/{scene}.toml"));
    let simulation = Simulation {
        scene: Scene::load(scene_path).unwrap(),
        rate_hz: 200,
        seed: 42,
        pacing: Default::default(),
        frame_limit: None,
    };
    let (pipeline, outputs) = simulation
        .spawn(
            &demo_plugins(),
            &SpaceConfig::load(repo("config/space.example.toml")).unwrap(),
            &inputs,
            Box::new(FakeAlertSink::new()),
            None,
        )
        .unwrap();
    let (alerts, frames): (Vec<_>, Vec<_>) = outputs
        .into_iter()
        .partition(|output| matches!(output, PipelineOutput::Alert(_)));
    let alerts = alerts
        .into_iter()
        .filter_map(|output| match output {
            PipelineOutput::Alert(alert) => Some(alert),
            PipelineOutput::Frame { .. } => None,
        })
        .collect();
    assert_eq!(pipeline.join().unwrap().frames as usize, frames.len());
    let logged = fs::read_to_string(&inputs.alert_log)
        .unwrap()
        .lines()
        .count();
    fs::remove_dir_all(&logs).unwrap();
    (frames, alerts, logged)
}

#[test]
fn walk_produces_estimated_tracks_near_the_scripted_position() {
    let (frames, _, _) = run("walk");
    assert_eq!(frames.len(), 78);
    let mut errors = Vec::new();
    for frame in &frames {
        let PipelineOutput::Frame {
            tracks,
            diagnostics,
            timings,
            ..
        } = frame
        else {
            unreachable!()
        };
        assert_eq!(diagnostics.ground_truth.len(), 1);
        assert_eq!(diagnostics.height_source, HeightSource::Scripted);
        assert!(diagnostics.estimated);
        assert!(diagnostics.middleman.is_some());
        assert!(timings.end_to_end > timings.dsp);
        if let Some(error) = diagnostics
            .middleman
            .as_ref()
            .and_then(|d| d.mean_error_m())
        {
            assert!(tracks.iter().all(|t| t.position.z.is_some()));
            errors.push(error);
        }
    }
    assert!(errors.len() >= 70, "{} estimates", errors.len());
    let mean = errors.iter().sum::<f64>() / errors.len() as f64;
    assert!(mean < 0.15, "mean error {mean} m");
}

#[test]
fn walking_into_a_zone_raises_a_zone_entry_and_logs_it() {
    let (_, alerts, logged) = run("walk");
    let zones: Vec<_> = alerts
        .iter()
        .filter(|a| matches!(a.kind, AlertKind::ZoneEntry))
        .map(|a| a.zone_id)
        .collect();
    // walk.toml starts in the Doorway zone (id 1) and ends in the Bed zone (id 2).
    assert!(zones.contains(&Some(2)), "{alerts:?}");
    assert_eq!(logged, alerts.len());
}

#[test]
fn two_occupants_tracks_both_walkers_without_id_switches() {
    let (frames, _, _) = run("two-occupants");
    assert_eq!(frames.len(), 78);
    let both_matched = frames
        .iter()
        .filter(|frame| {
            matches!(
                frame,
                PipelineOutput::Frame { diagnostics, .. }
                    if diagnostics
                        .middleman
                        .as_ref()
                        .is_some_and(|d| d.matches.len() == 2)
            )
        })
        .count();
    assert!(both_matched >= 55, "only {both_matched} dual-track frames");
}

#[test]
fn scripted_fall_and_sit_behave_as_expected() {
    assert_eq!(possible_falls(&run_scripted("fall")), 1, "scripted fall");
    assert_eq!(possible_falls(&run_scripted("sit")), 0, "scripted sit");
}

#[test]
fn estimated_fall_and_sit_behave_as_expected() {
    assert_eq!(possible_falls(&run("fall").1), 1, "estimated fall");
    assert_eq!(possible_falls(&run("sit").1), 0, "estimated sit");
}
