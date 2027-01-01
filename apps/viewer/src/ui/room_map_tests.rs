//! Drive the Room map design (#113) headlessly, like `interaction_tests`.
use super::{interaction_tests::Harness, *};
use crate::alarms::Alarm;

type Labels = Vec<(String, egui::Rect)>;

fn has(labels: &Labels, text: &str) -> bool {
    labels.iter().any(|(label, _)| label == text)
}

fn rect(labels: &Labels, text: &str) -> egui::Rect {
    (labels.iter().find(|(label, _)| label == text))
        .unwrap_or_else(|| panic!("missing {text}: {labels:?}"))
        .1
}

/// The title of the fall card. The tile of the zone says the same further left.
fn fall_card(labels: &Labels) -> egui::Rect {
    let titles = labels.iter().filter(|(text, _)| text == "Possible fall");
    (titles.map(|(_, rect)| *rect))
        .max_by(|a, b| a.left().total_cmp(&b.left()))
        .unwrap_or_else(|| panic!("no fall card: {labels:?}"))
}

/// A Room map with the two demo zones and one person standing in the bed zone.
fn room_map(width: f32, height: f32) -> Harness {
    let mut h = Harness::new(width, height);
    let world = h.app.world_mut();
    world.insert_resource(StageOverlay {
        zones: vec![
            ("Doorway".into(), [0.0, 0.0], [1.0, 1.5]),
            ("Bed".into(), [3.0, 1.5], [4.5, 3.0]),
        ],
        zone_ids: vec![1, 42],
        ..default()
    });
    person_at(&mut h, 3.5, 2.0);
    h
}

fn person_at(h: &mut Harness, x: f64, y: f64) {
    let position = cc_core::Position { x, y, z: Some(1.0) };
    let grid = cc_core::OccupancyGrid {
        origin: [0.; 3],
        dimensions: [1; 3],
        extent: [5., 4., 2.5],
        voxel_size: [5., 4., 2.5],
        cells: vec![cc_core::OccupancyState::Unknown],
    };
    let world = h.app.world_mut();
    // Track 1, which is also the track of `Harness::fall`.
    let point = world.resource::<Room>().floor_position(x, y);
    world.resource_mut::<TrackTrails>().put(1, point);
    world.resource_mut::<LatestOccupancy>().0 = Some(cc_core::OccupancyFrame {
        timestamp: 1,
        grid,
        centroids: vec![position],
    });
}

fn wait(h: &mut Harness, seconds: u64) {
    let time = std::time::Duration::from_secs(seconds);
    h.app.world_mut().resource_mut::<Time>().advance_by(time);
}

fn settle(h: &mut Harness) -> Labels {
    h.draw(vec![]);
    h.draw(vec![])
}

#[test]
fn the_view_starts_dark_in_2d_and_both_choices_are_kept_as_settings() {
    let mut h = room_map(1280., 760.);
    h.app.world_mut().insert_resource(RoomView::stub());
    settle(&mut h);
    let settings = |h: &Harness| *h.app.world().resource::<Settings>();
    let dark = |h: &Harness| {
        let theme = h.app.world().resource::<Theme>();
        theme.egui_style().visuals.dark_mode
    };
    assert_eq!(settings(&h), Settings::default());
    assert!(dark(&h) && !h.controls.plan.three_d);
    h.click("3D");
    assert!(settings(&h).three_d);
    h.click("View");
    h.click("Light");
    settle(&mut h);
    assert!(settings(&h).light && !dark(&h));
    // The saved choices are what a restart shows.
    let mut h = room_map(1280., 760.);
    h.app.world_mut().insert_resource(RoomView::stub());
    *h.app.world_mut().resource_mut::<Settings>() = Settings {
        three_d: true,
        light: true,
    };
    settle(&mut h);
    assert!(h.controls.plan.three_d && !dark(&h));
    assert!(h.app.world().resource::<RoomView>().enabled);
}

#[test]
fn zones_in_3d_are_named_under_the_pointer_or_when_the_tiles_are_hidden() {
    let mut h = room_map(1280., 760.);
    h.app.world_mut().insert_resource(RoomView::stub());
    h.click("3D");
    // The tiles, on the left, name every zone too.
    let on_map = |labels: &Labels| -> Vec<String> {
        (labels.iter())
            .filter(|(text, at)| at.left() > 280. && ["Bed", "Doorway"].contains(&&**text))
            .map(|(text, _)| text.clone())
            .collect()
    };
    let mut named = Vec::new();
    for x in (300..920).step_by(40) {
        for y in (140..720).step_by(20) {
            let pointer = egui::pos2(x as f32, y as f32);
            let labels = h.draw(vec![egui::Event::PointerMoved(pointer)]);
            named.push(on_map(&labels));
        }
    }
    assert!(
        named.iter().any(Vec::is_empty),
        "the pointer is off the zones"
    );
    assert!(named.iter().all(|names| names.len() <= 1));
    for zone in ["Bed", "Doorway"] {
        assert!(named.iter().any(|names| names == &[zone]), "no {zone}");
    }
    h.draw(vec![egui::Event::PointerMoved(egui::pos2(20., 740.))]);
    let world = h.app.world_mut();
    world.resource_mut::<PanelVisibility>().expanded = true;
    settle(&mut h);
    assert_eq!(on_map(&h.draw(vec![])).len(), 2, "no tiles to be the key");
}

#[test]
fn care_hides_the_scripted_rings_in_3d_as_it_does_in_2d() {
    let mut h = room_map(1280., 760.);
    h.app.world_mut().insert_resource(RoomView::stub());
    h.click("3D");
    settle(&mut h);
    let layers = |h: &Harness| {
        let view = h.app.world().resource::<RoomView>();
        (
            view.enabled,
            view.scripted,
            view.grid,
            view.cells,
            view.radios,
        )
    };
    let grid = h.controls.plan.grid;
    assert_eq!(layers(&h), (true, false, grid, false, false), "Care");
    h.click("Engineering");
    settle(&mut h);
    assert_eq!(layers(&h), (true, true, grid, true, true), "Engineering");
}

#[test]
fn care_lets_go_of_a_radio_that_only_engineering_shows() {
    let mut h = room_map(1280., 760.);
    h.click("Engineering");
    h.click("AP 1");
    let selected = Some(plan::Selection::AccessPoint(0));
    assert_eq!(h.controls.plan.selection, selected);
    h.click("Care");
    settle(&mut h);
    assert_eq!(h.controls.plan.selection, None);
}

#[test]
fn a_possible_fall_names_the_place_and_age_beside_the_room() {
    for (width, height) in [(640., 480.), (1280., 760.), (1920., 1080.)] {
        let mut h = room_map(width, height);
        h.fall();
        settle(&mut h);
        wait(&mut h, 12);
        // The place is where it happened, not where the person is now.
        person_at(&mut h, 0.5, 0.5);
        let labels = settle(&mut h);
        assert!(!has(&labels, "Care alert"), "no pop-up over the room");
        let fall = fall_card(&labels);
        // The zone entries carry the same words, so look right below the title.
        let below = fall.translate(egui::vec2(0., fall.height()));
        assert!(
            (labels.iter()).any(|(text, at)| text == "Bed · 12 s ago" && at.intersects(below)),
            "{labels:?}"
        );
        let person = rect(&labels, "Person");
        assert!(person.right() < fall.left(), "{person:?} {fall:?}");
        h.click(if has(&labels, "Dismiss") {
            "Dismiss"
        } else {
            "Dismiss for now"
        });
        assert_eq!(h.log().unacknowledged_high(), 1, "dismissing keeps it open");
        assert!(h.log().popup().is_none());
        assert!(has(&settle(&mut h), "Possible fall"));
    }
}

#[test]
fn mark_as_seen_works_by_mouse_and_keyboard() {
    let mut h = room_map(1280., 760.);
    h.fall();
    h.click("Mark as seen");
    assert_eq!(h.log().unacknowledged_high(), 0);
    let key = |key, pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: default(),
    };
    for _ in 0..40 {
        h.draw(vec![key(egui::Key::Tab, true), key(egui::Key::Tab, false)]);
        let labels = settle(&mut h);
        let target = rect(&labels, "Mark as seen").center();
        let focus = h.ctx.memory(|memory| memory.focused());
        let focused = focus.and_then(|id| h.ctx.read_response(id));
        if focused.is_some_and(|response| response.rect.contains(target)) {
            h.draw(vec![key(egui::Key::Enter, true)]);
            h.draw(vec![key(egui::Key::Enter, false)]);
            assert_eq!(h.log().unacknowledged(), 2);
            return;
        }
    }
    panic!("the button cannot be reached with Tab");
}

#[test]
fn only_visible_titles_confirm_delivery() {
    let mut h = room_map(640., 480.);
    h.app
        .insert_resource(super::interaction_tests::log_with_events(60));
    h.fall();
    let (tx, _rx) = crate::bridge::channel();
    let (_sink, confirmations) = crate::dashboard_sink::DashboardSink::new(tx, default());
    h.app.insert_resource(confirmations);
    settle(&mut h);
    let mut log = h.app.world_mut().resource_mut::<AlertLog>();
    // The dashboard already confirmed what it drew: the fall and the newest
    // row. The oldest row is far below the fold, so it is still waiting.
    assert_eq!(log.confirm_drawn(&[77, 60, 1]), [1]);
}

#[test]
fn care_shows_no_latency_coordinates_or_radios() {
    let mut h = room_map(1280., 1400.);
    let slow = Some(std::time::Duration::from_millis(400));
    h.app.world_mut().resource_mut::<AlertLog>().push(
        cc_core::Alert {
            id: 90,
            kind: cc_core::AlertKind::ZoneEntry,
            timestamp: 1,
            track_id: Some(1),
            zone_id: Some(1),
        },
        slow,
    );
    let technical = |text: &str| {
        text.ends_with(" ms") || text.ends_with(" m") && text.contains(", ") || text == "AP 1"
    };
    let labels = settle(&mut h);
    assert!(has(&labels, "Doorway · just now"), "{labels:?}");
    assert!(!has(&labels, "High latency"));
    let leaked: Vec<_> = labels.iter().filter(|(text, _)| technical(text)).collect();
    assert!(leaked.is_empty(), "{leaked:?}");
    h.click("Engineering");
    let labels = settle(&mut h);
    for text in ["High latency", "Telemetry", "Radios", "AP 1"] {
        assert!(has(&labels, text), "missing {text}: {labels:?}");
    }
    assert!(labels.iter().any(|(text, _)| technical(text)));
}

#[test]
fn a_lost_feed_says_it_is_not_monitoring_and_where_the_person_was() {
    let mut h = room_map(1280., 760.);
    let labels = settle(&mut h);
    assert!(has(&labels, "1 person") && has(&labels, "Occupied"));
    assert!(has(&labels, "Just now") && !has(&labels, "just now"));
    assert!(!has(&labels, "Not monitoring"));
    h.app.world_mut().resource_mut::<BridgeStats>().connected = false;
    wait(&mut h, 120);
    let labels = settle(&mut h);
    for text in ["Not monitoring", "Last seen: Bed, 2 min ago", "Unknown"] {
        assert!(has(&labels, text), "missing {text}: {labels:?}");
    }
    assert!(!has(&labels, "Occupied") && !has(&labels, "Empty"));
}

#[test]
fn a_failed_replay_still_says_where_the_person_was_last_seen() {
    let mut h = room_map(1280., 760.);
    settle(&mut h);
    // The bridge clears the occupancy when a replay fails.
    let world = h.app.world_mut();
    let mut stats = world.resource_mut::<BridgeStats>();
    stats.connected = false;
    stats.replay = crate::bridge::ReplayStatus::Failed("the replay stopped".into());
    world.resource_mut::<LatestOccupancy>().0 = None;
    wait(&mut h, 12);
    let labels = settle(&mut h);
    for text in ["Not monitoring", "Last seen: Bed, 12 s ago"] {
        assert!(has(&labels, text), "missing {text}: {labels:?}");
    }
    assert!(!has(&labels, "Nobody seen in this session."));
    // Starting another scenario is a new session, which forgets the place.
    let mut stats = h.app.world_mut().resource_mut::<BridgeStats>();
    stats.replay = crate::bridge::ReplayStatus::Playing;
    let labels = settle(&mut h);
    assert!(has(&labels, "Nobody seen in this session."), "{labels:?}");
}

#[test]
fn text_and_panels_grow_on_a_large_screen() {
    let sizes = [(1280., 760.), (1920., 1080.)].map(|(width, height)| {
        let mut h = room_map(width, height);
        settle(&mut h);
        h.app.world().resource::<Theme>().size.clone()
    });
    assert!(sizes[1].body > sizes[0].body);
    assert!(sizes[1].left_panel_width > sizes[0].left_panel_width);
    assert!(sizes[1].right_panel_width > sizes[0].right_panel_width);
}

#[test]
fn small_windows_keep_tiles_alerts_and_details_reachable_without_unaligned_panels() {
    for (width, height) in [(640., 480.), (809., 591.), (927., 657.), (1066., 707.)] {
        let mut h = room_map(width, height);
        let labels = settle(&mut h);
        for text in ["In the room", "3 open alerts", "Zone entry"] {
            assert!(has(&labels, text), "missing {text} at {width}: {labels:?}");
        }
        h.click("Engineering");
        let labels = settle(&mut h);
        if has(&labels, "Details") {
            h.click("Details");
        }
        let labels = settle(&mut h);
        assert!(has(&labels, "In the room"), "{labels:?}");
        assert!(!has(&labels, "Unaligned"), "at {width} x {height}");
    }
}

#[test]
fn tuning_edits_the_users_theme_and_not_the_room_map_colours() {
    let mut h = room_map(1280., 760.);
    h.app.world_mut().resource_mut::<PanelVisibility>().tuning = true;
    h.click("Reduce motion");
    settle(&mut h);
    let shown = h.app.world().resource::<Theme>().clone();
    assert!(shown.behaviour.reduced_motion);
    let users = h.controls.room.base_mut(&shown);
    assert!(users.behaviour.reduced_motion);
    assert_eq!(users.surface, Theme::default().surface);
    assert_ne!(users.surface, shown.surface);
}

#[test]
fn bulk_acknowledge_leaves_alerts_that_care_hides_open() {
    let mut h = room_map(1280., 760.);
    let slow = Some(std::time::Duration::from_millis(400));
    let entry = cc_core::Alert {
        id: 90,
        kind: cc_core::AlertKind::ZoneEntry,
        timestamp: 1,
        track_id: Some(1),
        zone_id: Some(1),
    };
    h.app
        .world_mut()
        .resource_mut::<AlertLog>()
        .push(entry, slow);
    h.fall();
    // Three zone entries, the slow one, the fall, and the hidden condition.
    assert_eq!(h.log().unacknowledged(), 6);
    let more = |h: &mut Harness| {
        let labels = settle(h);
        let heading = (labels.iter())
            .find(|(label, _)| label.contains("open alert"))
            .unwrap_or_else(|| panic!("no heading: {labels:?}"));
        h.click_at(egui::pos2(1280. - 12. - 16., heading.1.center().y));
    };
    more(&mut h);
    h.click("Mark all but falls as seen");
    let open: Vec<_> = (h.log().ordered())
        .filter(|alarm| !alarm.acknowledged)
        .map(Alarm::title)
        .collect();
    assert_eq!(open, ["Possible fall", "High latency"]);
    // Engineering lists the condition, so there the same action covers it.
    h.click("Engineering");
    more(&mut h);
    h.click("Mark all but falls as seen");
    assert_eq!(h.log().unacknowledged(), h.log().unacknowledged_high());
}

#[test]
fn a_zone_with_a_possible_fall_still_shows_who_is_there() {
    for (width, height) in [(640., 480.), (1280., 760.), (1920., 1080.)] {
        let mut h = room_map(width, height);
        h.fall();
        let labels = settle(&mut h);
        assert!(has(&labels, "Bed · Occupied"), "{labels:?}");
        // The person leaves the bed, and the fall stays open.
        person_at(&mut h, 2.0, 0.5);
        let labels = settle(&mut h);
        assert!(has(&labels, "Bed · Empty"), "{labels:?}");
        h.app.world_mut().resource_mut::<BridgeStats>().connected = false;
        let labels = settle(&mut h);
        assert!(has(&labels, "Bed · Unknown"), "{labels:?}");
    }
}

#[test]
fn the_open_alert_count_is_above_the_fall_it_includes() {
    let mut h = room_map(1280., 760.);
    h.fall();
    let labels = settle(&mut h);
    let count = rect(&labels, "4 open alerts");
    let fall = fall_card(&labels);
    let entry = rect(&labels, "Zone entry");
    assert!(count.bottom() < fall.top() && fall.bottom() < entry.top());
}
