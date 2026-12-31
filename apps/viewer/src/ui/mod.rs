//! Dock the viewer around one central floor plan. The map and labels share
//! the same clipped, logical-point viewport on all display scales (ADR 0007).

mod icons;
mod info_panel;
#[cfg(test)]
mod interaction_tests;
mod map_labels;
mod overlays;
mod places;
mod plan;
mod room_alerts;
mod room_map;
#[cfg(test)]
mod room_map_tests;
mod room_tiles;
mod telemetry;
mod top_bar;
mod tuning;
mod widgets;

use bevy::{
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    ecs::system::SystemParam,
    prelude::*,
};
use bevy_egui::{
    EguiContexts, EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass, PrimaryEguiContext, egui,
};

use crate::{
    alert_log::AlertLog,
    bridge::{
        BridgeStats, FeedName, LatestDiagnostics, LatestOccupancy, LatestTracks, StageLatency,
    },
    dashboard_sink::AlertConfirmations,
    pipeline_source::StageOverlay,
    room_view::RoomView,
    scenario::Scenarios,
    scene::{Devices, Room, TrackTrails},
    settings::Settings,
    telemetry::InputRate,
    theme::{ApplyTheme, Theme, ThemeFile, fonts_ready},
};

/// Which floating or full-size views are open.
#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct PanelVisibility {
    /// The theme tuning window (F12).
    tuning: bool,
    /// The map fills the space of the status tiles.
    expanded: bool,
}

/// Who the screen is for. Care shows what a caregiver needs (FR-08);
/// Engineering adds telemetry.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ViewMode {
    /// Caregiver view.
    #[default]
    Care,
    /// Developer view with telemetry.
    Engineering,
}

/// Owns the single camera used for the native floor plan and all controls.
pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        // The egui camera is named below. Left on, bevy_egui would also give
        // the 3D room camera a primary context when both spawn together.
        app.insert_resource(EguiGlobalSettings {
            auto_create_primary_context: false,
            ..default()
        })
        .add_plugins(EguiPlugin::default());
        init_resources(app);
        app.add_systems(Startup, |mut commands: Commands| {
            commands.spawn((Camera2d, Msaa::Off, PrimaryEguiContext));
        })
        .add_systems(Update, toggle_tuning)
        .add_systems(
            EguiPrimaryContextPass,
            layout.after(ApplyTheme).run_if(fonts_ready),
        );
    }
}

/// Resources the dashboard reads that no other plugin is sure to provide.
fn init_resources(app: &mut App) {
    app.init_resource::<PanelVisibility>()
        .init_resource::<ViewMode>()
        .init_resource::<Settings>()
        // Only real-stage launches fill it; the walking demo has none.
        .init_resource::<StageOverlay>();
}

fn toggle_tuning(keys: Res<ButtonInput<KeyCode>>, mut panels: ResMut<PanelVisibility>) {
    if keys.just_pressed(KeyCode::F12) {
        panels.tuning = !panels.tuning;
    }
}

#[derive(SystemParam)]
struct Feed<'w> {
    stats: Res<'w, BridgeStats>,
    occupancy: Res<'w, LatestOccupancy>,
    tracks: Res<'w, LatestTracks>,
    trails: Res<'w, TrackTrails>,
    name: Res<'w, FeedName>,
    input_rate: Res<'w, InputRate>,
    stage_latency: Res<'w, StageLatency>,
    pipeline: Res<'w, LatestDiagnostics>,
    overlay: Res<'w, StageOverlay>,
    diagnostics: Res<'w, DiagnosticsStore>,
    room: Res<'w, Room>,
    time: Res<'w, Time>,
    confirmations: Option<Res<'w, AlertConfirmations>>,
}

impl Feed<'_> {
    fn devices(&self) -> &Devices {
        self.overlay.devices(&self.room)
    }

    fn render_fps(&self) -> Option<f64> {
        self.diagnostics
            .get(&FrameTimeDiagnosticsPlugin::FPS)
            .and_then(|d| d.smoothed())
    }
    fn session_ns(&self) -> Option<u64> {
        self.occupancy.0.as_ref().map(|frame| frame.timestamp)
    }
}

#[derive(SystemParam)]
struct ViewState<'w> {
    theme: ResMut<'w, Theme>,
    file: ResMut<'w, ThemeFile>,
    panels: ResMut<'w, PanelVisibility>,
    mode: ResMut<'w, ViewMode>,
    settings: ResMut<'w, Settings>,
    log: ResMut<'w, AlertLog>,
    scenarios: Option<ResMut<'w, Scenarios>>,
    room_view: Option<ResMut<'w, RoomView>>,
}

#[derive(Default)]
struct Controls {
    plan: plan::Plan,
    room: room_map::RoomMap,
    tuning_status: Option<String>,
}

fn layout(
    mut contexts: EguiContexts,
    feed: Feed,
    mut view: ViewState,
    mut controls: Local<Controls>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let mut root = egui::Ui::new(
        ctx.clone(),
        egui::Id::new("viewer-root"),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    dashboard(&mut root, &feed, &mut view, &mut controls);
    Ok(())
}

/// Draws the dashboard, the tuning window over it, and confirms every alert
/// that was really shown.
fn dashboard(root: &mut egui::Ui, feed: &Feed, view: &mut ViewState, controls: &mut Controls) {
    let now = feed.time.elapsed_secs_f64();
    let window = root.max_rect().size();
    view.log
        .note_arrivals(now, |alarm| places::of_alarm(feed, alarm));
    controls.room.observe(feed, now);
    let light = view.settings.light;
    controls.room.sync(window, light, &mut view.theme);
    controls.plan.three_d = view.settings.three_d;
    let canvas = view.theme.surface.canvas.egui();
    root.painter().rect_filled(root.max_rect(), 0.0, canvas);
    let drawn = room_map::show(root, feed, view, controls);
    view.settings.three_d = controls.plan.three_d;
    let ViewState {
        theme,
        file,
        panels,
        log,
        ..
    } = view;
    if panels.tuning {
        tuning::show(
            root.ctx(),
            theme,
            controls.room.base_mut(theme),
            file,
            &mut panels.tuning,
            &mut controls.tuning_status,
        );
    }
    if let Some(confirmations) = &feed.confirmations
        && !root.ctx().will_discard()
    {
        confirmations.set_panel_open(drawn.is_some());
        if let Some(drawn) = drawn {
            for id in log.confirm_drawn(&drawn) {
                confirmations.confirm(id);
            }
        }
    }
}

/// The plan, and the 3D room's settings from the same layers menu.
#[allow(clippy::too_many_arguments)]
fn draw_plan(
    ui: &mut egui::Ui,
    theme: &Theme,
    feed: &Feed,
    log: &AlertLog,
    panels: &mut PanelVisibility,
    mode: ViewMode,
    plan: &mut plan::Plan,
    room_view: Option<&mut RoomView>,
) {
    plan.room_texture = room_view.as_deref().map(|view| view.texture);
    plan.show(ui, theme, feed, log, panels, mode);
    if let Some(view) = room_view {
        view.enabled = plan.three_d;
        view.size = plan.room_size;
        view.cells = plan.cells && !plan.simple;
        view.trails = plan.trails;
        view.zones = plan.zones;
        view.scripted = plan.ghost && !plan.simple;
        view.grid = plan.grid;
        view.radios = !plan.simple;
        view.orbit = plan.orbit;
    }
}

fn panel_at(
    ui: &mut egui::Ui,
    theme: &Theme,
    rect: egui::Rect,
    name: &str,
    draw: impl FnOnce(&mut egui::Ui),
) {
    if !rect.is_positive() {
        return;
    }
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(name).max_rect(rect));
    child.shrink_clip_rect(rect);
    widgets::panel_frame(theme).show(&mut child, |ui| {
        ui.set_min_size(ui.available_size());
        ui.shrink_clip_rect(ui.max_rect());
        draw(ui);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f12_toggles_the_tuning_panel() {
        let mut app = App::new();
        app.init_resource::<PanelVisibility>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, toggle_tuning);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F12);
        app.update();
        assert!(app.world().resource::<PanelVisibility>().tuning);
    }
}
