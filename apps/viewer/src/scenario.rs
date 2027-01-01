//! Switch the feed between the walking demo, the configured pipeline and the
//! simulator's example scenes without restarting the viewer.

use std::{
    hash::{BuildHasher as _, RandomState},
    path::PathBuf,
};

use anyhow::{Context as _, Result, ensure};
use bevy::prelude::{App, IntoScheduleConfigs, Plugin, PreUpdate, Resource, World, error};
use cc_mapping::{SpaceConfig, VoxelGrid};
use cc_sim::Scene;

use crate::{
    alert_log::AlertLog,
    bridge::{
        self, BridgeStats, LatestDiagnostics, LatestOccupancy, LatestTracks, PipelineReceiver,
        StageLatency,
    },
    dashboard_sink::AlertConfirmations,
    fake_source,
    pipeline_source::{self, PipelineSourcePlugin},
    scene::TrackTrails,
    telemetry::InputRate,
};

/// The `cc-sim` example scenes, built into the viewer so the menu works from
/// any directory.
const EXAMPLES: [(&str, &str); 9] = [
    (
        "Walk",
        include_str!("../../../crates/cc-sim/scenes/walk.toml"),
    ),
    (
        "Long walk",
        include_str!("../../../crates/cc-sim/scenes/viewer-walk.toml"),
    ),
    (
        "Sit down",
        include_str!("../../../crates/cc-sim/scenes/sit.toml"),
    ),
    (
        "Fall",
        include_str!("../../../crates/cc-sim/scenes/fall.toml"),
    ),
    (
        "Two occupants",
        include_str!("../../../crates/cc-sim/scenes/two-occupants.toml"),
    ),
    (
        "Random walk",
        include_str!("../../../crates/cc-sim/scenes/random-walk.toml"),
    ),
    (
        "Random walk with falls",
        include_str!("../../../crates/cc-sim/scenes/random-walk-falls.toml"),
    ),
    (
        "Walk, stop, walk",
        include_str!("../../../crates/cc-sim/scenes/walk-stop-walk.toml"),
    ),
    (
        "One still, one walking",
        include_str!("../../../crates/cc-sim/scenes/one-still-one-walking.toml"),
    ),
];

/// A feed the caregiver can select from the View menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scenario {
    /// The continuous walking demo.
    Demo,
    /// The file passed with `--pipeline`.
    Configured,
    /// One of the built-in example scenes, by index.
    Example(usize),
}

impl Scenario {
    /// The name shown in the menu and, while it runs, in the top bar.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Demo => "Walking demo",
            Self::Configured => "Configuration file",
            Self::Example(i) => EXAMPLES.get(i).map_or("Example", |e| e.0),
        }
    }
}

/// Why an example scene cannot run, shown on its greyed-out menu entry.
pub(crate) const DOES_NOT_FIT: &str =
    "This scene was written for config/space.example.toml and leaves the loaded room";

/// Whether every occupant in each example stays inside the grid for `space`,
/// from the floor to the top of their body. Poses between keyframes are
/// linear blends, so checking the keyframes covers the whole box.
fn examples_fitting(space: &SpaceConfig) -> Vec<bool> {
    EXAMPLES
        .iter()
        .map(|(_, scene)| Scene::from_toml(scene).is_ok_and(|scene| fits_space(&scene, space)))
        .collect()
}

/// Whether every occupant in `scene` stays inside the grid for `space`.
fn fits_space(scene: &Scene, space: &SpaceConfig) -> bool {
    let Ok(grid) = VoxelGrid::new(space) else {
        return false;
    };
    let inside = |x, y, z| grid.world_to_voxel([x, y, z]).is_ok();
    scene
        .occupants()
        .iter()
        .flat_map(|o| &o.keyframes)
        .all(|k| inside(k.x_m, k.y_m, 0.0) && inside(k.x_m, k.y_m, k.height_m.next_down()))
}

/// The route seed written in each example scene, by index, or `None` for a
/// scene whose occupants all follow keyframes.
fn file_seeds() -> Vec<Option<u64>> {
    EXAMPLES
        .iter()
        .map(|(_, scene)| Scene::from_toml(scene).ok().and_then(|s| s.route_seed()))
        .collect()
}

/// Seeds drawn by **New seed** stay below this, so they are easy to note down.
const NEW_SEED_LIMIT: u64 = 1_000_000;

/// The running scenario and a switch requested by the interface.
#[derive(Resource, Clone)]
pub(crate) struct Scenarios {
    /// The scenario now running.
    pub(crate) current: Scenario,
    requested: Option<Scenario>,
    space: SpaceConfig,
    /// Whether each example scene stays inside `space`, by index.
    fits: Vec<bool>,
    /// The `--pipeline` file and the space given with it, if any.
    configured: Option<(PathBuf, Option<PathBuf>)>,
    /// Run example scenes through the real DSP, mapping and alert stages
    /// rather than replaying their scripted positions.
    pub(crate) estimated: bool,
    /// Where example scenes run through the real stages log their alerts.
    logs: PathBuf,
    /// The route seed each example scene runs with, by index, or `None` for
    /// a scene without a generated route.
    seeds: Vec<Option<u64>>,
    /// The text in the menu's seed box, filled in with the running seed.
    pub(crate) seed_text: String,
}

impl Scenarios {
    /// Every selectable scenario, in menu order.
    pub(crate) fn available(&self) -> impl Iterator<Item = Scenario> + use<> {
        let configured = self.configured.as_ref().map(|_| Scenario::Configured);
        [Scenario::Demo]
            .into_iter()
            .chain(configured)
            .chain((0..EXAMPLES.len()).map(Scenario::Example))
    }

    /// Whether `scenario` can run in the loaded room. Only an example scene
    /// written for another room cannot.
    pub(crate) fn fits(&self, scenario: Scenario) -> bool {
        match scenario {
            Scenario::Example(i) => self.fits.get(i).copied().unwrap_or(false),
            Scenario::Demo | Scenario::Configured => true,
        }
    }

    /// Choose estimated or scripted positions for the example scenes. A
    /// running example restarts in the new mode on the next update.
    pub(crate) fn set_estimated(&mut self, estimated: bool) {
        if self.estimated != estimated {
            self.estimated = estimated;
            if let Scenario::Example(_) = self.current {
                self.requested = Some(self.current);
            }
        }
    }

    /// Switch on the next update. Requesting the current scenario restarts it.
    pub(crate) fn request(&mut self, scenario: Scenario) {
        self.requested = Some(scenario);
    }

    /// The route seed of the running scenario, if it is an example scene with
    /// a generated route.
    pub(crate) fn route_seed(&self) -> Option<u64> {
        self.seed_of(self.current)
    }

    fn seed_of(&self, scenario: Scenario) -> Option<u64> {
        match scenario {
            Scenario::Example(i) => self.seeds.get(i).copied().flatten(),
            Scenario::Demo | Scenario::Configured => None,
        }
    }

    /// Restart the running example with its routes generated from `seed`.
    /// Does nothing for a scenario without a generated route.
    pub(crate) fn set_seed(&mut self, seed: u64) {
        if let Scenario::Example(i) = self.current
            && let Some(Some(current)) = self.seeds.get_mut(i)
        {
            *current = seed;
            self.seed_text = seed.to_string();
            self.requested = Some(self.current);
        }
    }

    /// Restart the running example with a freshly drawn route seed.
    pub(crate) fn new_seed(&mut self) {
        let previous = self.route_seed();
        let hasher = RandomState::new();
        // Draw again in the rare case the new seed matches the running one.
        let seed = (0_u64..)
            .map(|n| hasher.hash_one(n) % NEW_SEED_LIMIT)
            .find(|&seed| Some(seed) != previous)
            .unwrap_or_default();
        self.set_seed(seed);
    }

    /// Apply the seed typed in the seed box. Returns `false`, changing
    /// nothing, if the text is not a whole number from 0 to 2^64 - 1.
    pub(crate) fn apply_seed_text(&mut self) -> bool {
        match self.seed_text.trim().parse() {
            Ok(seed) => {
                self.set_seed(seed);
                true
            }
            Err(_) => false,
        }
    }

    fn refill_seed_text(&mut self) {
        self.seed_text = self.route_seed().map(|s| s.to_string()).unwrap_or_default();
    }
}

#[cfg(test)]
impl Scenarios {
    /// Scenarios for interface tests, showing `current` as running without
    /// starting a feed.
    pub(crate) fn for_tests(space: SpaceConfig, current: Scenario) -> Self {
        let mut scenarios = ScenarioPlugin::new(space, None).0;
        scenarios.current = current;
        scenarios.refill_seed_text();
        scenarios
    }

    /// The switch the interface has asked for, if any.
    pub(crate) fn requested(&self) -> Option<Scenario> {
        self.requested
    }
}

/// Lets the interface restart or replace the feed while the app runs.
pub(crate) struct ScenarioPlugin(Scenarios);

impl ScenarioPlugin {
    /// `space` is the room on screen. Every scenario maps into it.
    pub(crate) fn new(space: SpaceConfig, configured: Option<(PathBuf, Option<PathBuf>)>) -> Self {
        Self(Scenarios {
            current: configured
                .as_ref()
                .map_or(Scenario::Demo, |_| Scenario::Configured),
            requested: None,
            estimated: true,
            logs: pipeline_source::default_log_dir(),
            fits: examples_fitting(&space),
            seeds: file_seeds(),
            seed_text: String::new(),
            space,
            configured,
        })
    }
}

impl Plugin for ScenarioPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<PipelineSourcePlugin>() {
            app.add_plugins(PipelineSourcePlugin);
        }
        app.insert_resource(self.0.clone())
            .add_systems(PreUpdate, switch.before(bridge::drain_pipeline));
    }
}

fn switch(world: &mut World) {
    let Some(mut scenarios) = world.get_resource_mut::<Scenarios>() else {
        return;
    };
    let Some(choice) = scenarios.requested.take() else {
        return;
    };
    scenarios.current = choice;
    scenarios.refill_seed_text();
    let scenarios = scenarios.clone();
    // Without confirmations or a receiver, the old producer stops waiting.
    world.remove_resource::<AlertConfirmations>();
    world.remove_resource::<PipelineReceiver>();
    pipeline_source::stop(world);
    // A new session: no positions, trails, alerts or counters carry over.
    reset::<BridgeStats>(world);
    reset::<LatestOccupancy>(world);
    reset::<LatestTracks>(world);
    reset::<LatestDiagnostics>(world);
    reset::<StageLatency>(world);
    reset::<pipeline_source::StageOverlay>(world);
    reset::<TrackTrails>(world);
    reset::<AlertLog>(world);
    reset::<InputRate>(world);
    if let Err(err) = launch(world, choice, &scenarios) {
        error!("could not start {}: {err:#}", choice.label());
        pipeline_source::fail(world, choice.label(), format!("{err:#}"));
    }
}

fn launch(world: &mut World, choice: Scenario, scenarios: &Scenarios) -> Result<()> {
    match choice {
        Scenario::Demo => fake_source::spawn_demo(world, fake_source::demo_room(&scenarios.space)?),
        Scenario::Configured => {
            let (path, space) = scenarios
                .configured
                .as_ref()
                .context("no configuration file was given")?;
            let (_, launch, name) = pipeline_source::load(path, space.as_deref())?;
            pipeline_source::queue(world, launch, name);
        }
        Scenario::Example(i) => {
            let (name, scene) = EXAMPLES.get(i).context("unknown example scene")?;
            let scene = match scenarios.seed_of(choice) {
                Some(seed) => Scene::from_toml_with_route_seed(scene, seed),
                None => Scene::from_toml(scene),
            }?;
            ensure!(
                scenarios.fits(choice) && fits_space(&scene, &scenarios.space),
                "{name}: {DOES_NOT_FIT}"
            );
            let launch = pipeline_source::example(
                scene,
                scenarios.space.clone(),
                scenarios.estimated,
                &scenarios.logs,
            )?;
            pipeline_source::queue(world, launch, name);
        }
    }
    Ok(())
}

fn reset<T: Resource + Default>(world: &mut World) {
    if world.contains_resource::<T>() {
        world.insert_resource(T::default());
    }
}

#[cfg(test)]
mod tests {
    use std::{
        thread,
        time::{Duration, Instant},
    };

    use cc_pipeline::{FakeOptions, PipelineOutput};
    use cc_sim::{Scene, SimulatedSource};

    use super::*;
    use crate::bridge::LatestDiagnostics;
    use crate::bridge::{BridgePlugin, FeedName, ReplayStatus};
    use cc_pipeline::HeightSource;

    fn example_space() -> SpaceConfig {
        SpaceConfig::from_toml(include_str!("../../../config/space.example.toml")).unwrap()
    }

    /// Alert logs for examples run through the real stages, outside the repo.
    fn test_logs() -> PathBuf {
        std::env::temp_dir().join(format!("cc-viewer-scenario-{}", std::process::id()))
    }

    #[test]
    fn examples_that_leave_a_custom_room_are_refused() {
        assert!(examples_fitting(&example_space()).iter().all(|&fits| fits));
        let mut small = example_space();
        small.width = 1.0;
        small.depth = 1.0;
        small.validate().unwrap();
        let mut app = App::new();
        app.add_plugins((BridgePlugin, ScenarioPlugin::new(small, None)));
        app.world_mut().resource_mut::<Scenarios>().logs = test_logs();
        let walk = Scenario::Example(0);
        assert!(!app.world().resource::<Scenarios>().fits(walk));
        assert!(app.world().resource::<Scenarios>().fits(Scenario::Demo));
        app.world_mut().resource_mut::<Scenarios>().request(walk);
        app.update();
        assert!(matches!(
            &app.world().resource::<BridgeStats>().replay,
            ReplayStatus::Failed(reason) if reason.contains("leaves the loaded room")
        ));
    }

    #[test]
    fn every_example_scene_replays_in_the_default_space() {
        let plugins = include_str!("../../../config/viewer-walk.example.toml");
        let config = cc_pipeline::parse_pipeline_config(plugins).unwrap().0;
        for (name, scene) in EXAMPLES {
            let source = SimulatedSource::new(Scene::from_toml(scene).unwrap(), 30, 42).unwrap();
            let (pipeline, outputs) = cc_pipeline::spawn_ground_truth(
                &config,
                &FakeOptions::default(),
                source,
                &example_space(),
            )
            .unwrap();
            let frames = outputs
                .iter()
                .filter(|o| matches!(o, PipelineOutput::Frame { .. }))
                .count();
            pipeline.join().unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(frames > 0, "{name} produced no frames");
        }
    }

    fn wait_for_frame(app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while app.world().resource::<BridgeStats>().frames == 0 {
            assert!(Instant::now() < deadline, "no frame arrived");
            app.update();
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn switching_replaces_the_feed_and_starts_a_new_session() {
        let space = example_space();
        let mut app = App::new();
        app.add_plugins((
            BridgePlugin,
            fake_source::FakeSourcePlugin::new(&space).unwrap(),
            ScenarioPlugin::new(space, None),
        ));
        app.world_mut().resource_mut::<Scenarios>().logs = test_logs();
        wait_for_frame(&mut app);
        assert_eq!(app.world().resource::<FeedName>().0, "Simulated feed");

        let fall = Scenario::Example(3);
        let menu: Vec<_> = app.world().resource::<Scenarios>().available().collect();
        assert!(menu.contains(&fall) && !menu.contains(&Scenario::Configured));
        app.world_mut().resource_mut::<Scenarios>().request(fall);
        app.update();
        assert_eq!(app.world().resource::<FeedName>().0, "Fall");
        assert_eq!(
            app.world().resource::<BridgeStats>().replay,
            ReplayStatus::Playing
        );
        wait_for_frame(&mut app);
        assert_eq!(app.world().resource::<Scenarios>().current, fall);
        let height = |app: &App| {
            app.world()
                .resource::<LatestDiagnostics>()
                .frame
                .height_source
        };
        assert_eq!(
            height(&app),
            HeightSource::Scripted,
            "examples start estimated"
        );
        let estimated = |app: &App| app.world().resource::<LatestDiagnostics>().frame.estimated;
        assert!(estimated(&app), "real stages");

        app.world_mut()
            .resource_mut::<Scenarios>()
            .set_estimated(false);
        app.update();
        wait_for_frame(&mut app);
        assert_eq!(app.world().resource::<FeedName>().0, "Fall");
        assert_eq!(height(&app), HeightSource::Mapped, "scripted replay");
        assert!(!estimated(&app), "scripted replay");

        app.world_mut()
            .resource_mut::<Scenarios>()
            .request(Scenario::Demo);
        app.update();
        let stats = app.world().resource::<BridgeStats>();
        assert_eq!(stats.replay, ReplayStatus::Inactive);
        assert_eq!(app.world().resource::<FeedName>().0, "Simulated feed");
        wait_for_frame(&mut app);
    }

    fn seed_app() -> App {
        let space = example_space();
        let mut app = App::new();
        app.add_plugins((BridgePlugin, ScenarioPlugin::new(space, None)));
        let mut scenarios = app.world_mut().resource_mut::<Scenarios>();
        scenarios.logs = test_logs();
        scenarios.estimated = false;
        app
    }

    #[test]
    fn the_seed_box_is_filled_in_and_a_typed_seed_restarts_the_walk() {
        let mut app = seed_app();
        let random_walk = Scenario::Example(5);
        assert_eq!(random_walk.label(), "Random walk");
        app.world_mut()
            .resource_mut::<Scenarios>()
            .request(random_walk);
        app.update();
        let scenarios = app.world().resource::<Scenarios>();
        assert_eq!(scenarios.route_seed(), Some(1));
        assert_eq!(scenarios.seed_text, "1");
        wait_for_frame(&mut app);

        let mut scenarios = app.world_mut().resource_mut::<Scenarios>();
        scenarios.seed_text = " 777 ".into();
        assert!(scenarios.apply_seed_text());
        assert_eq!(scenarios.route_seed(), Some(777));
        app.update();
        let scenarios = app.world().resource::<Scenarios>();
        assert_eq!(scenarios.current, random_walk);
        assert_eq!(scenarios.seed_text, "777");
        assert_eq!(app.world().resource::<BridgeStats>().frames, 0, "restarted");
        wait_for_frame(&mut app);

        let mut scenarios = app.world_mut().resource_mut::<Scenarios>();
        scenarios.seed_text = "not a seed".into();
        assert!(!scenarios.apply_seed_text());
        assert_eq!(scenarios.route_seed(), Some(777));
    }

    #[test]
    fn new_seed_draws_a_different_short_seed_and_keeps_it_per_scene() {
        let mut app = seed_app();
        let random_walk = Scenario::Example(5);
        app.world_mut()
            .resource_mut::<Scenarios>()
            .request(random_walk);
        app.update();
        let mut scenarios = app.world_mut().resource_mut::<Scenarios>();
        scenarios.new_seed();
        let seed = scenarios.route_seed().unwrap();
        assert_ne!(seed, 1);
        assert!(seed < NEW_SEED_LIMIT);
        assert_eq!(scenarios.seed_text, seed.to_string());
        app.update();
        assert_eq!(app.world().resource::<Scenarios>().current, random_walk);

        // Another scene keeps its own seed, and coming back keeps the new one.
        let walk_stop_walk = Scenario::Example(7);
        app.world_mut()
            .resource_mut::<Scenarios>()
            .request(walk_stop_walk);
        app.update();
        assert_eq!(app.world().resource::<Scenarios>().seed_text, "2");
        app.world_mut()
            .resource_mut::<Scenarios>()
            .request(random_walk);
        app.update();
        assert_eq!(
            app.world().resource::<Scenarios>().seed_text,
            seed.to_string()
        );
    }

    #[test]
    fn random_walk_with_falls_follows_random_walk_with_its_own_seed() {
        let mut app = seed_app();
        let falls = Scenario::Example(6);
        assert_eq!(falls.label(), "Random walk with falls");
        assert_eq!(Scenario::Example(5).label(), "Random walk");
        app.world_mut().resource_mut::<Scenarios>().request(falls);
        app.update();
        let scenarios = app.world().resource::<Scenarios>();
        assert_eq!(scenarios.current, falls);
        assert_eq!(scenarios.route_seed(), Some(1));
    }

    #[test]
    fn scenes_without_a_route_have_no_seed() {
        let mut app = seed_app();
        app.world_mut()
            .resource_mut::<Scenarios>()
            .request(Scenario::Example(0));
        app.update();
        let mut scenarios = app.world_mut().resource_mut::<Scenarios>();
        assert_eq!(scenarios.route_seed(), None);
        assert_eq!(scenarios.seed_text, "");
        scenarios.set_seed(5);
        scenarios.new_seed();
        assert_eq!(scenarios.route_seed(), None);
        assert!(scenarios.requested.is_none(), "nothing restarts");
        assert_eq!(scenarios.seed_of(Scenario::Demo), None);
    }
}
