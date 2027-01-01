//! Real-stage layers on the plan and in the 3D view: alert zones and the
//! reflection ray.

use bevy::prelude::Vec3;
use bevy_egui::egui::{Align2, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, vec2};
use cc_pipeline::ESTIMATED_TRACK_ID;

use super::{Feed, plan::Lens};
use crate::theme::{Rgb, Theme, TypeStep};

/// Alert zones in their own colours. The plan outlines and names each one.
/// The 3D scene draws the zones itself, so that people stand in front of
/// them, and only the names go on top: of the zone under the pointer, or of
/// every zone when `named`. A zone partly behind the 3D camera is skipped.
pub(super) fn zones(
    p: &Painter,
    t: &Theme,
    lens: Lens,
    feed: &Feed,
    pointer: Option<Pos2>,
    named: bool,
) {
    for (index, (name, [x0, y0], [x1, y1])) in feed.overlay.zones.iter().enumerate() {
        // Clockwise on screen, from the plan's top-left corner.
        let corners = [[x0, y1], [x1, y1], [x1, y0], [x0, y0]]
            .map(|[&x, &y]| lens.project(feed.room.floor_position(x, y)));
        let Some(corners) = corners.into_iter().collect::<Option<Vec<_>>>() else {
            continue;
        };
        let ink = t.zone_colour(index);
        if matches!(lens, Lens::Room { .. }) {
            if named || pointer.is_some_and(|pointer| surrounds(&corners, pointer)) {
                let sum = corners.iter().fold(Vec2::ZERO, |sum, c| sum + c.to_vec2());
                tag(p, t, (sum / corners.len() as f32).to_pos2(), name, ink);
            }
            continue;
        }
        let stroke = Stroke::new(1.5, ink.egui_alpha(200));
        let label = corners[0] + vec2(t.space(0.5), t.space(0.4));
        p.add(Shape::convex_polygon(corners, ink.egui_alpha(30), stroke));
        let font = t.strong(TypeStep::Meta);
        p.text(label, Align2::LEFT_TOP, name, font, ink.egui());
    }
}

/// Whether a convex outline goes around a point.
fn surrounds(outline: &[Pos2], point: Pos2) -> bool {
    let side = |i: usize| {
        let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
        let (edge, to) = (b - a, point - a);
        edge.x * to.y - edge.y * to.x
    };
    (0..outline.len()).all(|i| side(i) >= 0.0) || (0..outline.len()).all(|i| side(i) <= 0.0)
}

/// A zone name on its own background, so the room's lines do not cross it.
fn tag(p: &Painter, t: &Theme, centre: Pos2, name: &str, ink: Rgb) {
    let colour = t.text.primary.egui();
    let text = p.layout_no_wrap(name.to_owned(), t.strong(TypeStep::Meta), colour);
    let rect = Rect::from_center_size(centre, text.size() + vec2(t.size.body, t.size.body * 0.5));
    let fill = t.surface.panel.egui();
    let edge = Stroke::new(1.5, ink.egui());
    p.rect(rect, t.radius(), fill, edge, StrokeKind::Inside);
    p.galley(rect.center() - text.size() * 0.5, text, colour);
}

/// The latest reflection's bearing from the reference receiver, level with
/// it. It ends at the estimated position when there is one, otherwise at the
/// room edge.
pub(super) fn ray(p: &Painter, t: &Theme, lens: Lens, feed: &Feed) {
    let Some((_, receiver)) = feed
        .overlay
        .devices
        .as_ref()
        .and_then(|d| d.receivers.first())
    else {
        return;
    };
    let Some(reflection) = feed.pipeline.frame.reflections.first() else {
        return;
    };
    let (sin, cos) = reflection.bearing_rad.sin_cos();
    // Project +y runs into the screen, which is Bevy -z.
    let direction = Vec3::new(cos as f32, 0.0, -sin as f32);
    let edge = edge_distance(*receiver, direction, feed.room.footprint());
    let reach = feed
        .trails
        .active
        .get(&ESTIMATED_TRACK_ID)
        .map_or(edge, |trail| {
            receiver.with_y(0.0).distance(trail.latest).min(edge)
        });
    let (Some(start), Some(end)) = (
        lens.project(*receiver),
        lens.project(*receiver + direction * reach),
    ) else {
        return;
    };
    let stroke = Stroke::new(1.75, t.marker.receiver.egui_alpha(210));
    p.extend(Shape::dashed_line(&[start, end], stroke, 6.0, 4.0));
}

/// How far a level ray from `start` runs before it leaves the floor plan.
fn edge_distance(start: Vec3, direction: Vec3, size: bevy::math::Vec2) -> f32 {
    let exit = |from: f32, towards: f32, low: f32, high: f32| {
        if towards > f32::EPSILON {
            (high - from) / towards
        } else if towards < -f32::EPSILON {
            (low - from) / towards
        } else {
            f32::INFINITY
        }
    };
    let x = exit(start.x, direction.x, 0.0, size.x);
    let z = exit(start.z, direction.z, -size.y, 0.0);
    x.min(z).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_egui::egui::pos2;

    #[test]
    fn a_zone_is_under_the_pointer_only_inside_its_outline() {
        // A floor zone seen at an angle.
        let zone = [
            pos2(50., 0.),
            pos2(100., 40.),
            pos2(60., 80.),
            pos2(10., 40.),
        ];
        assert!(surrounds(&zone, pos2(55., 40.)));
        assert!(!surrounds(&zone, pos2(12., 5.)), "in the box around it");
        let mut other_way = zone;
        other_way.reverse();
        assert!(surrounds(&other_way, pos2(55., 40.)));
    }

    #[test]
    fn the_ray_stops_at_the_room_edge() {
        let size = bevy::math::Vec2::new(5.0, 4.0);
        // The demo receiver on the y = 0 wall, 1 m up.
        let receiver = Vec3::new(3.0, 1.0, 0.0);
        let into_room = Vec3::NEG_Z;
        assert_eq!(edge_distance(receiver, into_room, size), 4.0);
        assert_eq!(edge_distance(receiver, Vec3::X, size), 2.0);
        assert_eq!(edge_distance(receiver, Vec3::NEG_X, size), 3.0);
        let diagonal = Vec3::new(1.0, 0.0, -1.0).normalize();
        assert!((edge_distance(receiver, diagonal, size) - 2.0 * 2f32.sqrt()).abs() < 1e-5);
        // Pointing out through the wall it stands on, nothing is drawn.
        assert_eq!(edge_distance(receiver, Vec3::Z, size), 0.0);
    }
}
