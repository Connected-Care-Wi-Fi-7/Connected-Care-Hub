//! Diagram markers with short leaders and collision-aware label placement.
//!
//! Labels are placed in priority order (tracks, then devices, then scripted
//! positions) and each keeps the side it took last frame while that side
//! still fits, so labels do not jump around as markers move.

use std::collections::HashMap;

use bevy_egui::egui::{self, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, vec2};

use super::{
    Feed,
    icons::Icon,
    plan::{Plan, Projection, Selection},
};
use crate::{
    alert_log::AlertLog,
    theme::{Theme, TypeStep, track_colour},
};

/// Identifies a label from frame to frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum LabelKey {
    /// A track or device label.
    Mark(Selection),
    /// The scripted position at this index in the frame's ground truth.
    Scripted(usize),
    /// An occupancy centroid without a track, by index.
    Person(usize),
}

/// The side, as an index into [`SIDES`], each label used last frame.
pub(super) type LabelSides = HashMap<LabelKey, usize>;

/// Above, below, right, left: the order tried for a label with no history.
const SIDES: [(f32, f32); 4] = [(0.0, -1.0), (0.0, 1.0), (1.0, 0.0), (-1.0, 0.0)];

struct Mark {
    key: LabelKey,
    position: Pos2,
    selection: Option<Selection>,
    label: String,
    urgent: bool,
    style: MarkStyle,
}

#[derive(PartialEq)]
enum MarkStyle {
    Normal,
    Scripted,
    Held,
}

pub(super) fn show(
    ui: &Ui,
    p: &Painter,
    theme: &Theme,
    projection: Projection,
    feed: &Feed,
    log: &AlertLog,
    plan: &mut Plan,
) {
    let now = feed.time.elapsed_secs_f64();
    let mut points = Vec::new();
    if plan.ghost && feed.pipeline.estimated() {
        for (i, truth) in feed.pipeline.frame.ground_truth.iter().enumerate() {
            let at = feed.room.floor_position(truth.position.x, truth.position.y);
            points.push(Mark {
                key: LabelKey::Scripted(i),
                position: projection.project(at),
                selection: None,
                label: "Scripted position".into(),
                urgent: false,
                style: MarkStyle::Scripted,
            });
        }
    }
    let trails = &feed.trails.active;
    for (&id, trail) in trails {
        let position = projection.project(trail.position(now, theme));
        if plan.trails {
            let mut prev = None;
            let len = trail.history.len();
            let colour = track_colour(id);
            for (index, point) in trail
                .history
                .iter()
                .map(|&v| projection.project(v))
                .chain([position])
                .enumerate()
            {
                if let Some(previous) = prev {
                    let t = index as f32 / len.max(1) as f32;
                    p.line_segment(
                        [previous, point],
                        Stroke::new(
                            1.5 + t * 2.0,
                            theme.surface.canvas.mix(colour, 0.15 + t * 0.85).egui(),
                        ),
                    );
                }
                prev = Some(point);
            }
        }
        let urgent = log
            .ordered()
            .take(log.unacknowledged_high())
            .any(|a| a.track_id() == Some(id));
        points.push(Mark {
            key: LabelKey::Mark(Selection::Track(id)),
            position,
            selection: Some(Selection::Track(id)),
            label: if trail.held {
                "no reflection".into()
            } else {
                format!("Track {id}")
            },
            urgent,
            style: if trail.held {
                MarkStyle::Held
            } else {
                MarkStyle::Normal
            },
        });
    }
    for (i, centre) in feed
        .room
        .centroids(&feed.occupancy, feed.stats.positions_available())
        .enumerate()
    {
        // The demo delivers both an occupancy centroid and the corresponding
        // track on each tick. Do not draw a second person at that reading.
        if !trails.values().any(|t| !t.held && t.latest == centre) {
            points.push(Mark {
                key: LabelKey::Person(i),
                position: projection.project(centre),
                selection: None,
                label: "Person".into(),
                urgent: false,
                style: MarkStyle::Normal,
            });
        }
    }
    for (i, (name, ap)) in feed.devices().access_points.iter().enumerate() {
        points.push(Mark {
            key: LabelKey::Mark(Selection::AccessPoint(i)),
            position: projection.project(*ap),
            selection: Some(Selection::AccessPoint(i)),
            label: name.clone(),
            urgent: false,
            style: MarkStyle::Normal,
        });
    }
    for (i, (id, point)) in feed.devices().receivers.iter().enumerate() {
        points.push(Mark {
            key: LabelKey::Mark(Selection::Receiver(i)),
            position: projection.project(*point),
            selection: Some(Selection::Receiver(i)),
            label: id.clone(),
            urgent: false,
            style: MarkStyle::Normal,
        });
    }
    let bounds = p.clip_rect();
    let size = theme.control();
    points.retain(|point| bounds.contains(point.position));
    let marker_rect = |position| Rect::from_center_size(position, vec2(size, size));
    let mut occupied: Vec<_> = points.iter().map(|m| marker_rect(m.position)).collect();
    let mut active = Vec::with_capacity(points.len());
    for mark in &points {
        let target = marker_rect(mark.position);
        let selected = mark.selection.is_some() && mark.selection == plan.selection;
        let mut hovered = false;
        if let Some(selection) = mark.selection {
            let response = ui
                .interact(
                    target.intersect(bounds),
                    egui::Id::new(("marker", selection)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(&mark.label);
            hovered = response.hovered() || response.has_focus();
            if response.clicked() {
                plan.select(selection);
            }
        }
        marker(p, theme, mark, selected || hovered);
        active.push(selected || hovered);
    }
    // Labels go on top of every marker. Held warnings show even with
    // ordinary labels hidden.
    let mut order: Vec<_> = (0..points.len()).collect();
    order.sort_by_key(|&i| priority(&points[i]));
    let mut sides = LabelSides::with_capacity(points.len());
    for i in order {
        let mark = &points[i];
        let selected = mark.selection.is_some() && mark.selection == plan.selection;
        if mark.style == MarkStyle::Held || plan.labels || active[i] {
            let previous = plan.label_sides.get(&mark.key).copied();
            if let Some(side) = label(p, theme, mark, &mut occupied, selected, previous) {
                sides.insert(mark.key, side);
            }
        }
    }
    plan.label_sides = sides;
}

/// Lower is placed first. A person's label is never pushed aside by a device
/// or a scripted position.
fn priority(mark: &Mark) -> u8 {
    match (mark.style == MarkStyle::Held, mark.key) {
        (true, _) => 0,
        (false, LabelKey::Mark(Selection::Track(_))) => 1,
        (false, LabelKey::Person(_)) => 2,
        (false, LabelKey::Mark(_)) => 3,
        (false, LabelKey::Scripted(_)) => 4,
    }
}

fn marker(p: &Painter, t: &Theme, mark: &Mark, selected: bool) {
    let c = mark.position;
    let size = t.control();
    let access = matches!(mark.selection, Some(Selection::AccessPoint(_)));
    let receiver = matches!(mark.selection, Some(Selection::Receiver(_)));
    let ink = if mark.urgent {
        t.alarm.high
    } else if receiver {
        t.marker.receiver
    } else if access {
        t.marker.access_point
    } else {
        t.marker.person
    };
    let colour = match mark.selection {
        Some(Selection::Track(id)) if !mark.urgent => track_colour(id),
        _ => ink,
    };
    let radius = size * 0.48;
    if mark.style == MarkStyle::Scripted {
        let ring = Stroke::new(2.0, t.text.muted.egui());
        p.circle_stroke(c, radius * 1.1, ring);
        p.circle_stroke(c, radius * 0.45, Stroke::new(1.0, t.text.muted.egui()));
        return;
    }
    if selected || mark.urgent {
        p.circle_stroke(c, radius * 1.8, Stroke::new(1.5, ink.egui_alpha(156)));
    }
    if access || receiver {
        let r = Rect::from_center_size(c, vec2(size, size));
        p.add(t.control_shadow().as_shape(r, t.radius()));
        p.rect(
            r,
            t.radius(),
            t.surface.panel.egui(),
            Stroke::new(1.5, ink.egui()),
            StrokeKind::Inside,
        );
        let icon = if receiver {
            Icon::Receiver
        } else {
            Icon::Signal
        };
        icon.paint(p, c, size * 0.69, ink.egui());
    } else if mark.style == MarkStyle::Held {
        p.circle_filled(c, radius, t.surface.panel.egui());
        p.circle_filled(c, radius, ink.egui_alpha(42));
        p.circle_stroke(c, radius, Stroke::new(1.25, ink.egui_alpha(135)));
        Icon::Person.paint(p, c, size * 0.68, ink.egui());
    } else {
        p.circle_filled(c, radius * 1.68, colour.egui_alpha(38));
        p.circle_stroke(c, radius * 1.68, Stroke::new(1.25, colour.egui_alpha(95)));
        p.circle_filled(c, radius + 2.5, t.surface.panel.egui());
        p.circle_filled(c, radius, ink.egui());
        Icon::Person.paint(p, c, size * 0.68, t.text.on_accent.egui());
    }
}

/// Picks a side for a label: the previous side first if it still fits,
/// then above, below, right and left. A track label that fits nowhere free
/// overlaps rather than vanishing. Returns the side index and the rect.
fn place(
    c: Pos2,
    size: egui::Vec2,
    distance: f32,
    bounds: Rect,
    occupied: &[Rect],
    previous: Option<usize>,
    always: bool,
) -> Option<(usize, Rect)> {
    let rect = |side: usize| {
        let (x, y) = SIDES[side];
        let delta = vec2(x * (distance + size.x * 0.5), y * (distance + size.y * 0.5));
        Rect::from_center_size(c + delta, size)
    };
    let candidates = previous
        .into_iter()
        .chain(0..SIDES.len())
        .filter(|&side| side < SIDES.len());
    let inside = |side: &usize| bounds.contains_rect(rect(*side));
    candidates
        .clone()
        .filter(inside)
        .find(|&side| occupied.iter().all(|other| !other.intersects(rect(side))))
        .or_else(|| always.then(|| candidates.clone().find(inside)).flatten())
        .map(|side| (side, rect(side)))
}

fn label(
    p: &Painter,
    t: &Theme,
    mark: &Mark,
    occupied: &mut Vec<Rect>,
    selected: bool,
    previous: Option<usize>,
) -> Option<usize> {
    let accent = if mark.urgent {
        t.alarm.high
    } else {
        t.accent.selection
    };
    let solid = mark.urgent || selected;
    let (ink, fill) = if solid {
        (t.text.on_accent, accent)
    } else {
        (t.text.primary, t.surface.panel)
    };
    let text = p.layout_no_wrap(mark.label.clone(), t.strong(TypeStep::Meta), ink.egui());
    let body = t.size.body;
    let track = if let Some(Selection::Track(id)) = mark.selection
        && mark.style != MarkStyle::Held
    {
        Some(id)
    } else {
        None
    };
    let dot = if track.is_some() && !solid { body } else { 0.0 };
    let size = text.size() + vec2(body * 1.35 + dot, body * 0.6);
    let c = mark.position;
    let always = matches!(mark.selection, Some(Selection::Track(_)));
    let (side, rect) = place(
        c,
        size,
        t.control() * 1.08,
        p.clip_rect().shrink(2.0),
        occupied,
        previous,
        always,
    )?;
    occupied.push(rect.expand(3.0));
    let end = rect.clamp(c);
    let start = c + (end - c).normalized() * t.control() * 0.54;
    p.extend(Shape::dashed_line(
        &[start, end],
        Stroke::new(1.2, accent.egui()),
        2.2,
        2.2,
    ));
    let radius = size.y * 0.5;
    p.add(t.control_shadow().as_shape(rect, radius));
    p.rect(
        rect,
        radius,
        fill.egui(),
        Stroke::new(1.0, accent.egui()),
        StrokeKind::Inside,
    );
    if let Some(id) = track
        && !solid
    {
        let centre = rect.left_center() + vec2(body, 0.0);
        p.circle_filled(centre, body * 0.3, track_colour(id).egui());
        p.circle_stroke(centre, body * 0.3, Stroke::new(1.0, t.text.primary.egui()));
    }
    p.galley(
        rect.center() - (text.size() - vec2(dot, 0.0)) * 0.5,
        text,
        ink.egui(),
    );
    Some(side)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_avoid_other_markers_and_stay_inside_the_plan() {
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(200., 140.));
        let point = egui::pos2(100., 15.);
        let taken = Rect::from_center_size(egui::pos2(100., 70.), vec2(50., 28.));
        let (_, result) = place(point, vec2(48., 24.), 28., bounds, &[taken], None, false).unwrap();
        assert!(bounds.contains_rect(result));
        assert!(!result.intersects(taken));
        assert!(place(point, vec2(300., 24.), 28., bounds, &[], None, true).is_none());
    }

    #[test]
    fn a_label_keeps_its_previous_side_while_it_fits() {
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(400., 400.));
        let point = egui::pos2(200., 200.);
        let size = vec2(48., 24.);
        let (default, _) = place(point, size, 28., bounds, &[], None, false).unwrap();
        assert_eq!(default, 0, "above with no history");
        let (kept, _) = place(point, size, 28., bounds, &[], Some(3), false).unwrap();
        assert_eq!(kept, 3, "left stays left");
        let (_, left) = place(point, size, 28., bounds, &[], Some(3), false).unwrap();
        let (moved, _) = place(point, size, 28., bounds, &[left], Some(3), false).unwrap();
        assert_eq!(moved, 0, "a blocked side falls back to the usual order");
    }

    #[test]
    fn a_track_label_overlaps_rather_than_vanishing() {
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(400., 400.));
        let point = egui::pos2(200., 200.);
        let everywhere = [bounds];
        assert!(
            place(
                point,
                vec2(48., 24.),
                28.,
                bounds,
                &everywhere,
                Some(2),
                false
            )
            .is_none()
        );
        let (side, _) = place(
            point,
            vec2(48., 24.),
            28.,
            bounds,
            &everywhere,
            Some(2),
            true,
        )
        .unwrap();
        assert_eq!(side, 2);
    }
}
