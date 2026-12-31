//! The 3D room view (#27). A Bevy camera renders the room into an image that
//! the floor plan panel shows, so the view uses the central panel bounds as
//! its viewport and menus and pop-ups still draw on top of it (ADR 0007).

use std::f32::consts::FRAC_PI_2;

use bevy::{
    camera::{RenderTarget, visibility::RenderLayers},
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    prelude::*,
    render::render_resource::{Extent3d, TextureFormat},
};
use bevy_egui::{EguiTextureHandle, EguiUserTextures, egui};
use cc_pipeline::ESTIMATED_TRACK_ID;

use crate::{
    bridge::{BridgeStats, LatestDiagnostics, LatestOccupancy, LatestTracks},
    orbit::Orbit,
    pipeline_source::StageOverlay,
    scene::{Room, TrackTrails, grid_lines},
    theme::{Theme, track_colour},
};

/// Keeps the room's meshes, lights and lines out of the egui camera.
const LAYER: usize = 1;
/// Access point marker radius, in metres.
const AP_RADIUS: f32 = 0.12;
/// Receiver marker edge length, in metres.
const RECEIVER_SIZE: f32 = 0.16;
/// Radius of a person's head, in metres.
const HEAD_RADIUS: f32 = 0.15;
/// Radius of a person's body, in metres.
const BODY_RADIUS: f32 = 0.23;
/// Gap between the head and the body, in metres.
const NECK: f32 = 0.02;
/// Centroid height of a person when the source gives none, in metres.
pub(crate) const PERSON_HEIGHT: f32 = 0.85;
/// Outer radius of the floor ring at a scripted position, in metres.
const SCRIPTED_RADIUS: f32 = 0.27;
/// Opacity of occupied voxels, out of 255, so people inside stay visible.
const VOXEL_ALPHA: u8 = 90;
/// How often the last measured position pulses, in pulses per second.
const HELD_PULSE_HZ: f64 = 1.0;
/// Opacity of alert zones on the floor, out of 255.
const ZONE_ALPHA: u8 = 50;

/// Spawns the 3D room and renders it while the plan shows the 3D view.
pub struct RoomViewPlugin;

impl Plugin for RoomViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_gizmo_group::<RoomGizmos>()
            .insert_resource(GlobalAmbientLight {
                brightness: 400.0,
                ..default()
            })
            .add_systems(Startup, (setup, keep_lines_in_3d))
            .add_systems(
                Update,
                (
                    resize, recolour, outline, radios, zones, voxels, people, held, markings,
                ),
            );
    }
}

/// The view state the plan panel reads and writes.
#[derive(Resource)]
pub(crate) struct RoomView {
    /// Show the 3D view instead of the 2D plan. 2D is the default.
    pub(crate) enabled: bool,
    /// Image size the panel wants, in physical pixels.
    pub(crate) size: UVec2,
    /// Show occupied voxels (the plan's "Occupied cells" layer).
    pub(crate) cells: bool,
    /// Show movement trails (the plan's "Movement trails" layer).
    pub(crate) trails: bool,
    /// Show floor grid lines (the plan's "Grid" layer).
    pub(crate) grid: bool,
    /// Show scripted positions (the plan's "Scripted position" layer).
    pub(crate) scripted: bool,
    /// Show alert zones on the floor.
    pub(crate) zones: bool,
    /// Show access points and receivers.
    pub(crate) radios: bool,
    /// The camera position the panel has steered to, once it has one.
    pub(crate) orbit: Option<Orbit>,
    /// The rendered room, for egui.
    pub(crate) texture: egui::TextureId,
    image: Handle<Image>,
    floor: Handle<StandardMaterial>,
    access_point: Handle<StandardMaterial>,
    receiver: Handle<StandardMaterial>,
    voxel: Handle<StandardMaterial>,
    held: Handle<StandardMaterial>,
    cube: Handle<Mesh>,
    area: Handle<Mesh>,
    person: Handle<Mesh>,
    body: Handle<Mesh>,
    ap_mesh: Handle<Mesh>,
    receiver_mesh: Handle<Mesh>,
}

#[cfg(test)]
impl RoomView {
    /// A view without a GPU, so tests of the panel can switch to 3D.
    pub(crate) fn stub() -> Self {
        Self {
            enabled: false,
            size: UVec2::ONE,
            cells: true,
            trails: true,
            zones: true,
            radios: true,
            grid: true,
            scripted: true,
            orbit: None,
            texture: egui::TextureId::User(0),
            image: default(),
            floor: default(),
            access_point: default(),
            receiver: default(),
            voxel: default(),
            held: default(),
            cube: default(),
            area: default(),
            person: default(),
            body: default(),
            ap_mesh: default(),
            receiver_mesh: default(),
        }
    }
}

#[derive(Component)]
struct Voxel;

/// The coloured floor area of an alert zone.
#[derive(Component)]
struct Zone;

/// An access point or receiver marker.
#[derive(Component)]
struct Radio;

/// One part of the last measured position's marker.
#[derive(Component)]
struct HeldPart {
    shape: PartShape,
}

/// One part of a track's marker: a ball on a half pill.
#[derive(Component)]
struct PersonPart {
    id: u64,
    shape: PartShape,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum PartShape {
    Head,
    /// The round top of the half pill.
    Shoulders,
    /// The straight part of the half pill, down to the floor.
    Body,
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct RoomGizmos;

#[derive(Component)]
struct RoomCamera;

fn target(size: UVec2) -> Extent3d {
    Extent3d {
        width: size.x.max(1),
        height: size.y.max(1),
        ..default()
    }
}

fn keep_lines_in_3d(mut gizmos: ResMut<GizmoConfigStore>) {
    gizmos.config_mut::<RoomGizmos>().0.render_layers = RenderLayers::layer(LAYER);
}

fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut textures: ResMut<EguiUserTextures>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    room: Res<Room>,
    theme: Res<Theme>,
) {
    let layer = RenderLayers::layer(LAYER);
    let mut image = Image::new_target_texture(1, 1, TextureFormat::Bgra8UnormSrgb, None);
    // The camera redraws every pixel each frame, so keep no CPU copy and do
    // not copy old pixels across a resize (render targets cannot be copied).
    image.data = None;
    image.copy_on_resize = false;
    let image = images.add(image);
    let matte = |colour: Color| StandardMaterial {
        base_color: colour,
        perceptual_roughness: 1.0,
        reflectance: 0.1,
        ..default()
    };
    let view = RoomView {
        enabled: false,
        size: UVec2::ONE,
        cells: true,
        trails: true,
        scripted: true,
        grid: true,
        zones: true,
        radios: true,
        orbit: None,
        texture: textures.add_image(EguiTextureHandle::Strong(image.clone())),
        floor: materials.add(matte(theme.surface.panel.bevy())),
        access_point: materials.add(matte(theme.marker.access_point.bevy())),
        receiver: materials.add(matte(theme.marker.receiver.bevy())),
        voxel: materials.add(StandardMaterial {
            alpha_mode: AlphaMode::Blend,
            ..matte(theme.marker.person.bevy_alpha(VOXEL_ALPHA))
        }),
        held: materials.add(StandardMaterial {
            alpha_mode: AlphaMode::Blend,
            ..matte(track_colour(ESTIMATED_TRACK_ID).bevy())
        }),
        cube: meshes.add(Cuboid::from_length(1.0)),
        area: meshes.add(Plane3d::default().mesh().size(1.0, 1.0)),
        person: meshes.add(Sphere::new(1.0)),
        body: meshes.add(Cylinder::new(1.0, 1.0)),
        ap_mesh: meshes.add(Sphere::new(AP_RADIUS)),
        receiver_mesh: meshes.add(Cuboid::from_length(RECEIVER_SIZE)),
        image: image.clone(),
    };

    let size = room.footprint();
    commands.spawn((
        RoomCamera,
        Camera3d::default(),
        Camera {
            is_active: false,
            order: -1,
            clear_color: ClearColorConfig::Custom(theme.surface.raised.bevy()),
            ..default()
        },
        RenderTarget::Image(image.into()),
        // Keep theme colours close to their tokens, and avoid needing
        // Bevy's tone-mapping lookup tables.
        Tonemapping::None,
        DebandDither::Disabled,
        Orbit::fit(&room).transform(),
        layer.clone(),
    ));
    commands.spawn((
        DirectionalLight::default(),
        Transform::from_xyz(-1.0, 3.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
        layer.clone(),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(size.x, size.y))),
        MeshMaterial3d(view.floor.clone()),
        Transform::from_translation(room.centre()),
        layer.clone(),
    ));
    for (shape, mesh) in [
        (PartShape::Head, &view.person),
        (PartShape::Shoulders, &view.person),
        (PartShape::Body, &view.body),
    ] {
        commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(view.held.clone()),
            HeldPart { shape },
            Visibility::Hidden,
            layer.clone(),
        ));
    }
    commands.insert_resource(view);
}

/// Follows the panel's size and orbit, and only renders while the 3D view
/// is shown.
fn resize(
    view: Res<RoomView>,
    mut images: ResMut<Assets<Image>>,
    camera: Single<(&mut Camera, &mut Transform), With<RoomCamera>>,
) {
    let (mut camera, mut transform) = camera.into_inner();
    let active = view.enabled && view.size.min_element() > 1;
    camera.is_active = active;
    if let Some(orbit) = view.orbit.filter(|_| active) {
        *transform = orbit.transform();
    }
    let wanted = target(view.size);
    if active
        && images
            .get(&view.image)
            .is_some_and(|image| image.texture_descriptor.size != wanted)
        && let Some(mut image) = images.get_mut(&view.image)
    {
        image.texture_descriptor.size = wanted;
    }
}

/// Applies theme edits (F12) to the 3D view as they happen.
fn recolour(
    theme: Res<Theme>,
    view: Res<RoomView>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut camera: Single<&mut Camera, With<RoomCamera>>,
) {
    if !theme.is_changed() {
        return;
    }
    camera.clear_color = ClearColorConfig::Custom(theme.surface.raised.bevy());
    for (material, colour) in [
        (&view.floor, theme.surface.panel.bevy()),
        (&view.access_point, theme.marker.access_point.bevy()),
        (&view.receiver, theme.marker.receiver.bevy()),
        (&view.voxel, theme.marker.person.bevy_alpha(VOXEL_ALPHA)),
    ] {
        if let Some(mut material) = materials.get_mut(material) {
            material.base_color = colour;
        }
    }
}

/// The room's walls and ceiling as an outline, so people inside stay visible.
fn outline(
    view: Res<RoomView>,
    room: Res<Room>,
    theme: Res<Theme>,
    mut gizmos: Gizmos<RoomGizmos>,
) {
    if !view.enabled {
        return;
    }
    if view.grid {
        let subtle = theme.line.subtle.bevy();
        for (start, end) in floor_grid(&room, theme.behaviour.grid_every) {
            gizmos.line(start, end, subtle);
        }
    }
    let size = room.footprint();
    let height = room.height();
    gizmos.cube(
        Transform::from_translation(room.centre().with_y(height * 0.5))
            .with_scale(Vec3::new(size.x, height, size.y)),
        theme.line.strong.bevy(),
    );
}

/// The plan's grid lines across the floor, lifted below the trails so they do
/// not flicker against it.
fn floor_grid(room: &Room, every: u32) -> impl Iterator<Item = (Vec3, Vec3)> {
    let [width, depth] = room.footprint().to_array();
    let lift = Vec3::Y * 0.005;
    let across = grid_lines(width, room.voxel_size, every)
        .map(move |x| (Vec3::new(x, 0.0, 0.0), Vec3::new(x, 0.0, -depth)));
    let along = grid_lines(depth, room.voxel_size, every)
        .map(move |y| (Vec3::new(0.0, 0.0, -y), Vec3::new(width, 0.0, -y)));
    across.chain(along).map(move |(a, b)| (a + lift, b + lift))
}

/// Access points and receivers at their mounting height. A real-stage
/// scenario brings its own radios, so they are rebuilt when it changes.
fn radios(
    mut commands: Commands,
    view: Res<RoomView>,
    (room, overlay): (Res<Room>, Res<StageOverlay>),
    old: Query<Entity, With<Radio>>,
    mut shown: Local<bool>,
) {
    if !(room.is_changed() || overlay.is_changed() || view.radios != *shown) {
        return;
    }
    for entity in &old {
        commands.entity(entity).despawn();
    }
    *shown = view.radios;
    if !view.radios {
        return;
    }
    let devices = overlay.devices(&room);
    let access_points = devices
        .access_points
        .iter()
        .map(|ap| (ap, &view.ap_mesh, &view.access_point));
    let receivers = (devices.receivers.iter()).map(|rx| (rx, &view.receiver_mesh, &view.receiver));
    for ((_, point), mesh, material) in access_points.chain(receivers) {
        commands.spawn((
            Radio,
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(*point),
            RenderLayers::layer(LAYER),
        ));
    }
}

/// Alert zones as coloured areas on the floor. They are part of the scene, so
/// a person standing in front of one covers it. The outline is redrawn every
/// frame, and the areas are rebuilt when they change.
fn zones(
    mut commands: Commands,
    view: Res<RoomView>,
    (room, overlay, theme): (Res<Room>, Res<StageOverlay>, Res<Theme>),
    mut materials: ResMut<Assets<StandardMaterial>>,
    old: Query<Entity, With<Zone>>,
    mut gizmos: Gizmos<RoomGizmos>,
    mut shown: Local<bool>,
) {
    let show = view.enabled && view.zones;
    let areas = || {
        (overlay.zones.iter().enumerate()).map(|(index, (_, min, max))| {
            let [a, b] = [min, max].map(|[x, y]| room.floor_position(*x, *y));
            (theme.zone_colour(index), a, b)
        })
    };
    if show {
        for (colour, a, b) in areas() {
            // Just above the area, which is just above the floor.
            let [a, b] = [a, b].map(|corner| corner + Vec3::Y * 0.008);
            let corners = [a, a.with_x(b.x), b, b.with_x(a.x), a];
            gizmos.linestrip(corners, colour.bevy());
        }
    }
    let changed = room.is_changed() || overlay.is_changed() || theme.is_changed();
    if !changed && show == *shown {
        return;
    }
    *shown = show;
    for entity in &old {
        commands.entity(entity).despawn();
    }
    for (colour, a, b) in areas().filter(|_| show) {
        let size = (b - a).abs().with_y(1.0);
        commands.spawn((
            Zone,
            Mesh3d(view.area.clone()),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: colour.bevy_alpha(ZONE_ALPHA),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                ..default()
            })),
            Transform::from_translation((a + b) * 0.5 + Vec3::Y * 0.004).with_scale(size),
            RenderLayers::layer(LAYER),
        ));
    }
}

/// Rebuilds the occupied voxels when a new occupancy frame arrives.
// TODO(#140): reuse voxel entities instead of respawning them every frame.
fn voxels(
    mut commands: Commands,
    view: Res<RoomView>,
    (room, occupancy, stats): (Res<Room>, Res<LatestOccupancy>, Res<BridgeStats>),
    old: Query<Entity, With<Voxel>>,
    mut shown: Local<bool>,
) {
    let show = view.enabled && view.cells && stats.positions_available();
    if !occupancy.is_changed() && show == *shown {
        return;
    }
    *shown = show;
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let Some(frame) = occupancy.0.as_ref().filter(|_| show) else {
        return;
    };
    for (centre, size) in room.occupied_voxels(&frame.grid) {
        commands.spawn((
            Voxel,
            Mesh3d(view.cube.clone()),
            MeshMaterial3d(view.voxel.clone()),
            Transform::from_translation(centre).with_scale(size),
            RenderLayers::layer(LAYER),
        ));
    }
}

/// How tall a person's marker is, and how much its width shrinks when it is
/// low, as after a fall. The centroid is halfway up the body.
fn stature(centroid: f32) -> (f32, f32) {
    let height = (centroid * 2.0).clamp(0.4, 1.8);
    (height, (height / 1.2).min(1.0))
}

/// Height of the middle of a person's head above the floor.
pub(crate) fn head_height(centroid: f32) -> f32 {
    let (height, width) = stature(centroid);
    height - HEAD_RADIUS * width
}

/// Where a track's label and click target go: its head, at the same smoothed
/// floor position as the 2D plan.
pub(crate) fn track_position(id: u64, floor: Vec3, room: &Room, tracks: &LatestTracks) -> Vec3 {
    floor.with_y(head_height(centroid_height(id, room, tracks)))
}

/// The centroid height the source reports for a track, above the floor.
fn centroid_height(id: u64, room: &Room, tracks: &LatestTracks) -> f32 {
    tracks
        .0
        .iter()
        .find(|track| track.id == id)
        .and_then(|track| track.position.z)
        .map(|z| room.elevation(z))
        .filter(|height| height.is_finite())
        .unwrap_or(PERSON_HEIGHT)
}

/// Where a part of a person's marker goes, from the unit meshes.
fn part_transform(shape: PartShape, floor: Vec3, centroid: f32) -> Transform {
    let (height, width) = stature(centroid);
    let shoulders = height - (HEAD_RADIUS * 2.0 + NECK + BODY_RADIUS) * width;
    let radius = BODY_RADIUS * width;
    let (y, scale) = match shape {
        PartShape::Head => (head_height(centroid), Vec3::splat(HEAD_RADIUS * width)),
        PartShape::Shoulders => (shoulders, Vec3::splat(radius)),
        PartShape::Body => (shoulders * 0.5, Vec3::new(radius, shoulders, radius)),
    };
    Transform::from_translation(floor.with_y(y)).with_scale(scale)
}

/// One ball on a half pill per current track, in the track's colour.
fn people(
    mut commands: Commands,
    view: Res<RoomView>,
    (trails, tracks, room): (Res<TrackTrails>, Res<LatestTracks>, Res<Room>),
    (theme, time): (Res<Theme>, Res<Time>),
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut parts: Query<(Entity, &PersonPart, &mut Transform)>,
) {
    let now = time.elapsed_secs_f64();
    let mut placed = Vec::new();
    for (entity, part, mut transform) in &mut parts {
        match trails.active.get(&part.id) {
            Some(trail) => {
                let floor = trail.position(now, &theme);
                let centroid = centroid_height(part.id, &room, &tracks);
                *transform = part_transform(part.shape, floor, centroid);
                placed.push(part.id);
            }
            None => commands.entity(entity).despawn(),
        }
    }
    for (&id, trail) in trails.active.iter().filter(|(id, _)| !placed.contains(id)) {
        let floor = trail.position(now, &theme);
        let centroid = centroid_height(id, &room, &tracks);
        let material = materials.add(StandardMaterial {
            base_color: track_colour(id).bevy(),
            perceptual_roughness: 1.0,
            ..default()
        });
        for (shape, mesh) in [
            (PartShape::Head, &view.person),
            (PartShape::Shoulders, &view.person),
            (PartShape::Body, &view.body),
        ] {
            commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                part_transform(shape, floor, centroid),
                PersonPart { id, shape },
                RenderLayers::layer(LAYER),
            ));
        }
    }
}

/// The last measured position while the estimate is held: the track's person,
/// pulsing to show nobody is seen there right now.
fn held(
    view: Res<RoomView>,
    trails: Res<TrackTrails>,
    (theme, time): (Res<Theme>, Res<Time>),
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut parts: Query<(&HeldPart, &mut Transform, &mut Visibility)>,
) {
    let point = trails.held_position().filter(|_| view.enabled);
    for (part, mut transform, mut visibility) in &mut parts {
        *visibility = if point.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if let Some(point) = point {
            *transform = part_transform(part.shape, point, PERSON_HEIGHT);
        }
    }
    if point.is_some()
        && let Some(mut material) = materials.get_mut(&view.held)
    {
        let alpha = held_alpha(time.elapsed_secs_f64(), theme.behaviour.reduced_motion);
        material.base_color = track_colour(ESTIMATED_TRACK_ID).bevy().with_alpha(alpha);
    }
}

/// Opacity of the held person: a slow pulse, or steady with reduced motion.
fn held_alpha(seconds: f64, reduced_motion: bool) -> f32 {
    if reduced_motion {
        return 0.5;
    }
    let wave = (seconds * HELD_PULSE_HZ * std::f64::consts::TAU).sin() * 0.5 + 0.5;
    0.25 + 0.6 * wave as f32
}

/// Trails and scripted positions on the floor, and centroids that have no
/// track ID yet.
fn markings(
    view: Res<RoomView>,
    (trails, room, pipeline): (Res<TrackTrails>, Res<Room>, Res<LatestDiagnostics>),
    (occupancy, stats): (Res<LatestOccupancy>, Res<BridgeStats>),
    (theme, time): (Res<Theme>, Res<Time>),
    mut gizmos: Gizmos<RoomGizmos>,
) {
    if !view.enabled {
        return;
    }
    let now = time.elapsed_secs_f64();
    // Lift floor lines slightly so they do not flicker against the floor.
    let lift = Vec3::Y * 0.01;
    for (&id, trail) in &trails.active {
        let colour = track_colour(id).bevy();
        let floor = trail.position(now, &theme);
        if view.trails {
            let path = trail.history.iter().copied().chain([floor]);
            gizmos.linestrip(path.map(|point| point + lift), colour);
        }
    }
    if view.scripted && pipeline.estimated() {
        // Two rings flat on the floor, like the plan's, so they keep their
        // perspective as the camera turns.
        let muted = theme.text.muted.bevy();
        let flat = Quat::from_rotation_x(FRAC_PI_2);
        for truth in &pipeline.frame.ground_truth {
            let at = room.floor_position(truth.position.x, truth.position.y) + lift;
            let ring = Isometry3d::new(at, flat);
            gizmos.circle(ring, SCRIPTED_RADIUS, muted);
            gizmos.circle(ring, SCRIPTED_RADIUS * 0.4, muted);
        }
    }
    let person = theme.marker.person.bevy();
    for centre in room.centroids(&occupancy, stats.positions_available()) {
        // As in the 2D plan, skip a centroid that is also a track's reading.
        if !trails.active.values().any(|trail| trail.latest == centre) {
            let head = part_transform(PartShape::Head, centre, PERSON_HEIGHT);
            gizmos.sphere(head.translation, head.scale.x, person);
            let shoulders = part_transform(PartShape::Shoulders, centre, PERSON_HEIGHT);
            let length = shoulders.translation.y - BODY_RADIUS;
            let body = Capsule3d::new(BODY_RADIUS, length);
            gizmos.primitive_3d(
                &body,
                centre.with_y(shoulders.translation.y * 0.5 + BODY_RADIUS * 0.5),
                person,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_floor_grid_matches_the_plan_and_stays_on_the_floor() {
        let space =
            cc_mapping::SpaceConfig::from_toml(include_str!("../../../config/space.example.toml"))
                .unwrap();
        let room = crate::scene::ScenePlugin::new(space).room_for_tests();
        let [width, depth] = room.footprint().to_array();
        let lines: Vec<_> = floor_grid(&room, 1).collect();
        let expected = grid_lines(width, room.voxel_size, 1).count()
            + grid_lines(depth, room.voxel_size, 1).count();
        assert_eq!(lines.len(), expected);
        for (a, b) in lines {
            for point in [a, b] {
                assert!(point.y > 0.0 && point.y < 0.01);
                assert!((0.0..=width).contains(&point.x));
                assert!((-depth..=0.0).contains(&point.z));
            }
        }
    }

    #[test]
    fn the_held_person_pulses_but_stays_visible_and_steady_with_reduced_motion() {
        let alphas: Vec<f32> = (0..40)
            .map(|i| held_alpha(f64::from(i) * 0.025, false))
            .collect();
        let (low, high) = alphas
            .iter()
            .fold((1.0f32, 0.0f32), |(lo, hi), &a| (lo.min(a), hi.max(a)));
        assert!(low >= 0.25 && high <= 0.85, "{low}..{high}");
        assert!(high - low > 0.5, "one second covers a whole pulse");
        assert_eq!(held_alpha(0.3, true), held_alpha(0.8, true));
    }

    #[test]
    fn a_person_is_a_ball_on_a_half_pill_from_the_floor_up() {
        let floor = Vec3::new(2.0, 0.0, -1.0);
        // Standing, sitting, and lying after a fall.
        for centroid in [0.9, 0.5, 0.12] {
            let [head, shoulders, body] = [PartShape::Head, PartShape::Shoulders, PartShape::Body]
                .map(|shape| part_transform(shape, floor, centroid));
            let base = body.translation.y - body.scale.y * 0.5;
            assert!(base.abs() < 1e-5, "the body stands on the floor");
            let top = body.translation.y + body.scale.y * 0.5;
            assert!((top - shoulders.translation.y).abs() < 1e-5);
            assert!(body.scale.y > 0.0 && shoulders.scale.x == body.scale.x);
            // The head sits just above the shoulders.
            let gap = (head.translation.y - head.scale.y) - (top + shoulders.scale.y);
            assert!(gap > 0.0 && gap < 0.05, "{gap}");
            assert_eq!(head.translation.with_y(0.0), floor);
        }
        let height = |centroid| head_height(centroid);
        assert!(height(0.9) > height(0.5) && height(0.5) > height(0.12));
    }
}
