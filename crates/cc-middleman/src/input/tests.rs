use super::*;
use cc_core::{ComplexCsi, CsiLayout, CsiSession, CsiSourceError, CsiTensor};

struct ScriptedSource {
    session: CsiSession,
    polls: VecDeque<CsiPoll>,
}

impl CsiSource for ScriptedSource {
    fn session(&self) -> &CsiSession {
        &self.session
    }

    fn poll_frame(&mut self) -> Result<CsiPoll, CsiSourceError> {
        Ok(self.polls.pop_front().unwrap_or(CsiPoll::EndOfStream))
    }
}

fn test_session() -> CsiSession {
    CsiSession {
        layout: CsiLayout {
            tx_count: 1,
            rx_count: 2,
            subcarrier_indices: vec![-8, 8],
        },
        center_frequency_hz: 6_025_000_000,
        channel_bandwidth_hz: 160_000_000,
        subcarrier_spacing_hz: 78_125,
        amplitude_convention: "linear".into(),
    }
}

fn make_frame(time_ns: u64, chain0: [f64; 2], chain1: [f64; 2]) -> CsiFrame {
    let session = test_session();
    let data = vec![
        Some(ComplexCsi {
            real: chain0[0],
            imaginary: 0.0,
        }),
        Some(ComplexCsi {
            real: chain0[1],
            imaginary: 0.0,
        }),
        Some(ComplexCsi {
            real: chain1[0],
            imaginary: 0.0,
        }),
        Some(ComplexCsi {
            real: chain1[1],
            imaginary: 0.0,
        }),
    ];
    CsiFrame {
        captured_at_ns: time_ns,
        csi: CsiTensor::new(&session.layout, data).unwrap(),
    }
}

fn receiver(id: &str, chains: [usize; 2], polls: Vec<CsiPoll>) -> Receiver {
    Receiver::new(
        id.into(),
        chains,
        Box::new(ScriptedSource {
            session: test_session(),
            polls: polls.into(),
        }),
    )
}

#[test]
fn emits_windows_at_expected_midpoints_and_hops() {
    // 36 packets at 200 Hz (5 ms spacing) with window = 25, hop = 10:
    // windows at index 25 (midpoint index 12 = 60 ms) and index 35 (midpoint 22 = 110 ms).
    let polls: Vec<_> = (0..36_u64)
        .map(|i| CsiPoll::Frame(make_frame(i * 5_000_000, [1.0, 2.0], [3.0, 4.0])))
        .collect();
    let mut adapter = SimAdapter::new(vec![receiver("rx1", [0, 1], polls)], 200, 25);

    let mut midpoints = Vec::new();
    loop {
        match adapter.poll().unwrap() {
            Step::Buffered => {}
            Step::Window {
                midpoint_ns,
                end_ns,
            } => {
                assert_eq!(end_ns - midpoint_ns, 60_000_000);
                midpoints.push(midpoint_ns);
            }
            Step::End => break,
            Step::Pending => panic!("unexpected pending"),
        }
    }
    assert_eq!(midpoints, [60_000_000, 110_000_000]);
}

#[test]
fn pending_receiver_holds_other_receiver_without_losing_packets() {
    let rx1 = receiver(
        "rx1",
        [0, 1],
        (0..5_u64)
            .map(|i| CsiPoll::Frame(make_frame(i * 5_000_000, [i as f64, 0.0], [0.0, 0.0])))
            .collect(),
    );
    let mut rx2_polls = vec![CsiPoll::Pending, CsiPoll::Pending];
    rx2_polls.extend(
        (0..5_u64).map(|i| CsiPoll::Frame(make_frame(i * 5_000_000, [0.0, 0.0], [i as f64, 0.0]))),
    );
    let rx2 = receiver("rx2", [0, 1], rx2_polls);
    let mut adapter = SimAdapter::new(vec![rx1, rx2], 200, 5);

    assert!(matches!(adapter.poll().unwrap(), Step::Pending));
    assert!(matches!(adapter.poll().unwrap(), Step::Pending));
    for _ in 0..4 {
        assert!(matches!(adapter.poll().unwrap(), Step::Buffered));
    }
    assert!(matches!(adapter.poll().unwrap(), Step::Window { .. }));
    // Verify packet 0 was not dropped from rx1 while waiting for rx2.
    let win = adapter.receivers[0].window().unwrap();
    assert_eq!(win[0], Complex64::new(0.0, 0.0));
    assert_eq!(win[4], Complex64::new(1.0, 0.0));
}

#[test]
fn packet_gap_invalidates_only_affected_receiver_until_it_slides_out() {
    // rx1 skips packet index 2; rx2 has all 8 packets. Window = 5, hop = 1 (rate 20 -> hop 1).
    let rx1_polls: Vec<_> = (0..8_u64)
        .filter(|&i| i != 2)
        .map(|i| CsiPoll::Frame(make_frame(i * 50_000_000, [1.0, 1.0], [1.0, 1.0])))
        .collect();
    let rx2_polls: Vec<_> = (0..8_u64)
        .map(|i| CsiPoll::Frame(make_frame(i * 50_000_000, [1.0, 1.0], [1.0, 1.0])))
        .collect();
    let mut adapter = SimAdapter::new(
        vec![
            receiver("rx1", [0, 1], rx1_polls),
            receiver("rx2", [0, 1], rx2_polls),
        ],
        20,
        5,
    );

    let mut rx1_valid = Vec::new();
    let mut rx2_valid = Vec::new();
    loop {
        match adapter.poll().unwrap() {
            Step::Window { .. } => {
                rx1_valid.push(adapter.receivers[0].window().is_some());
                rx2_valid.push(adapter.receivers[1].window().is_some());
            }
            Step::Buffered => {}
            Step::End => break,
            Step::Pending => panic!("unexpected pending"),
        }
    }
    // Windows cover [0..5], [1..6], [2..7] (all contain gap at 2), then [3..8] (recovered!).
    assert_eq!(rx1_valid, [false, false, false, true]);
    assert_eq!(rx2_valid, [true, true, true, true]);
}

#[test]
fn snaps_jittered_timestamps_to_nearest_slot() {
    // At 200 Hz (5 ms slots), +/-1 ms jitter still lands in the intended slot.
    let offsets_ns: [i64; 5] = [0, -800_000, 900_000, -400_000, 1_100_000];
    let polls: Vec<_> = offsets_ns
        .into_iter()
        .enumerate()
        .map(|(i, jitter)| {
            let t = (i as i64 * 5_000_000 + jitter) as u64;
            CsiPoll::Frame(make_frame(t, [i as f64, 0.0], [0.0, 0.0]))
        })
        .collect();
    let mut adapter = SimAdapter::new(vec![receiver("rx1", [0, 1], polls)], 200, 5);
    for _ in 0..4 {
        assert!(matches!(adapter.poll().unwrap(), Step::Buffered));
    }
    assert!(matches!(adapter.poll().unwrap(), Step::Window { .. }));
    assert!(adapter.receivers[0].window().is_some());
}

#[test]
fn rejects_late_or_duplicate_slot_timestamps() {
    // Repeated / late timestamp landing in an already-consumed slot.
    let late = receiver(
        "rx1",
        [0, 1],
        vec![
            CsiPoll::Frame(make_frame(0, [1.0, 0.0], [0.0, 0.0])),
            CsiPoll::Frame(make_frame(1_000_000, [1.0, 0.0], [0.0, 0.0])),
        ],
    );
    let mut adapter = SimAdapter::new(vec![late], 200, 5);
    assert!(matches!(adapter.poll().unwrap(), Step::Buffered));
    assert!(matches!(adapter.poll(), Err(Error::Timing(id, 1_000_000)) if id == "rx1"));
}

#[test]
fn chain_wiring_reorders_antennas() {
    let polls = vec![CsiPoll::Frame(make_frame(0, [10.0, 20.0], [30.0, 40.0]))];
    let mut adapter = SimAdapter::new(vec![receiver("rx1", [1, 0], polls)], 20, 1);
    assert!(matches!(adapter.poll().unwrap(), Step::Window { .. }));
    let win = adapter.receivers[0].window().unwrap();
    let reals: Vec<f64> = win.iter().map(|c| c.re).collect();
    assert_eq!(reals, [30.0, 40.0, 10.0, 20.0]);
}
