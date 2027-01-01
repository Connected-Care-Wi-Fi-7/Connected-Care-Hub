use super::*;
use crate::LIGHT_SPEED_M_S;

fn two_receiver_floor() -> (Floor, DVec2, [[DVec2; 2]; 2], f64) {
    let tx = DVec2::new(0.0, 0.0);
    let pairs = [
        [DVec2::new(3.0, 0.0), DVec2::new(3.02, 0.0)],
        [DVec2::new(0.0, 3.0), DVec2::new(0.0, 3.02)],
    ];
    let wavelength = LIGHT_SPEED_M_S / 6_025_000_000.0;
    let floor = Floor::new(DVec2::ZERO, DVec2::new(5.0, 4.0), tx, &pairs, wavelength);
    (floor, tx, pairs, wavelength)
}

fn ideal_echo(tx: DVec2, [a, b]: [DVec2; 2], wavelength: f64, point: DVec2) -> Echo {
    let first = point.distance(a);
    let second = point.distance(b);
    Echo {
        length_m: point.distance(tx) + (first + second) / 2.0,
        phase_rad: TAU * (first - second) / wavelength,
        doppler_hz: 10.0,
        strength: 1.0,
    }
}

#[test]
fn disambiguates_mirrored_candidate_using_second_receiver() {
    let (floor, tx, pairs, wavelength) = two_receiver_floor();
    let target = DVec2::new(2.2, 1.8);
    let rx1 = ideal_echo(tx, pairs[0], wavelength, target);
    let rx2 = ideal_echo(tx, pairs[1], wavelength, target);

    let detections = floor.locate(&[Some(vec![rx1]), Some(vec![rx2])]);
    assert!(detections.isolated.is_empty());
    assert_eq!(detections.positions.len(), 1);
    assert!(detections.positions[0].distance(target) < 0.10);
}

#[test]
fn single_receiver_echo_in_multi_receiver_setup_is_isolated() {
    let (floor, tx, pairs, wavelength) = two_receiver_floor();
    let target = DVec2::new(2.0, 1.5);
    let rx1 = ideal_echo(tx, pairs[0], wavelength, target);

    // rx2 had a packet gap (None) — rx1 alone must be classified as isolated.
    let detections = floor.locate(&[Some(vec![rx1]), None]);
    assert!(detections.positions.is_empty());
    assert_eq!(detections.isolated.len(), 1);
}

#[test]
fn clusters_nearby_votes_within_threshold() {
    let (floor, tx, pairs, wavelength) = two_receiver_floor();
    let p1 = DVec2::new(2.50, 2.00);
    let p2 = DVec2::new(2.60, 2.05);
    let rx1 = ideal_echo(tx, pairs[0], wavelength, p1);
    let rx2 = ideal_echo(tx, pairs[1], wavelength, p2);

    let detections = floor.locate(&[Some(vec![rx1]), Some(vec![rx2])]);
    assert_eq!(detections.positions.len(), 1);
    assert!(detections.isolated.is_empty());
    let expected = (p1 + p2) / 2.0;
    assert!(detections.positions[0].distance(expected) < 0.10);
}
