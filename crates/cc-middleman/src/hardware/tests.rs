use super::*;
use crate::SpaceConfig;
use cc_core::{CsiLayout, CsiPoll, CsiSourceError};

struct StubSource {
    session: CsiSession,
}

impl CsiSource for StubSource {
    fn session(&self) -> &CsiSession {
        &self.session
    }

    fn poll_frame(&mut self) -> Result<CsiPoll, CsiSourceError> {
        Ok(CsiPoll::EndOfStream)
    }
}

fn session(center_hz: u64, rx_count: usize, tones: Vec<i32>) -> CsiSession {
    CsiSession {
        layout: CsiLayout {
            tx_count: 1,
            rx_count,
            subcarrier_indices: tones,
        },
        center_frequency_hz: center_hz,
        channel_bandwidth_hz: 160_000_000,
        subcarrier_spacing_hz: 78_125,
        amplitude_convention: "linear".into(),
    }
}

fn room() -> crate::VoxelGrid {
    let space =
        SpaceConfig::from_toml(include_str!("../../../../config/space.example.toml")).unwrap();
    crate::VoxelGrid::new(&space).unwrap()
}

type StreamMap = BTreeMap<String, StubSource>;
type AntennaMap = BTreeMap<String, Vec<[f64; 3]>>;

fn example_setup() -> (Hardware, StreamMap, AntennaMap) {
    let hardware = Hardware::from_toml(include_str!("../../hardware.toml")).unwrap();
    let common = session(6_025_000_000, 2, vec![-8, 0, 8]);
    let streams = BTreeMap::from([
        (
            "rx1".into(),
            StubSource {
                session: common.clone(),
            },
        ),
        ("rx2".into(), StubSource { session: common }),
    ]);
    let antennas = BTreeMap::from([
        ("rx1".into(), vec![[3.0, 0.0, 1.0], [3.02, 0.0, 1.0]]),
        ("rx2".into(), vec![[0.0, 3.0, 1.0], [0.0, 3.02, 1.0]]),
    ]);
    (hardware, streams, antennas)
}

#[test]
fn loads_example_hardware_wiring() {
    let (hardware, streams, antennas) = example_setup();
    assert!(
        hardware
            .connect(streams, 200, room().occupancy(), [0.0, 0.0, 1.0], antennas)
            .is_ok()
    );
}

#[test]
fn rejects_unknown_fields_and_invalid_chains() {
    assert!(Hardware::from_toml("extra = 1\nreceivers = []").is_err());

    let (_, streams, antennas) = example_setup();
    let bad = Hardware::from_toml(
        "[[receivers]]\nid = \"rx1\"\nchains = [0, 0]\n[[receivers]]\nid = \"rx2\"\nchains = [0, 1]\n",
    )
    .unwrap();
    assert!(matches!(
        bad.connect(streams, 200, room().occupancy(), [0.0, 0.0, 1.0], antennas),
        Err(Error::Receiver(id)) if id == "rx1"
    ));
}

#[test]
fn rejects_mismatched_receivers_or_radio_channels() {
    let (hardware, mut streams, antennas) = example_setup();
    streams.remove("rx2");
    assert!(matches!(
        hardware.connect(
            streams,
            200,
            room().occupancy(),
            [0.0, 0.0, 1.0],
            antennas.clone()
        ),
        Err(Error::Invalid(_))
    ));

    let (hardware, mut streams, antennas) = example_setup();
    streams.get_mut("rx2").unwrap().session.center_frequency_hz = 5_800_000_000;
    assert!(matches!(
        hardware.connect(streams, 200, room().occupancy(), [0.0, 0.0, 1.0], antennas),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn rejects_antenna_spacing_exceeding_half_wavelength() {
    let (hardware, streams, mut antennas) = example_setup();
    // At ~6.025 GHz, half-wavelength is ~2.49 cm; 5 cm must be rejected.
    antennas.insert("rx1".into(), vec![[3.0, 0.0, 1.0], [3.05, 0.0, 1.0]]);
    assert!(matches!(
        hardware.connect(streams, 200, room().occupancy(), [0.0, 0.0, 1.0], antennas),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn rejects_out_of_range_sample_rate() {
    let (hardware, streams, antennas) = example_setup();
    assert!(matches!(
        hardware.connect(streams, 20, room().occupancy(), [0.0, 0.0, 1.0], antennas),
        Err(Error::Invalid(_))
    ));
}
