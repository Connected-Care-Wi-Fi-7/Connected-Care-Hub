//! Exercise the real CLI against the fixed demo geometry with isolated local logs.
use super::{BIN, demo_config_in};
use std::{collections::HashMap, fs, path::PathBuf, process::Command};

struct Fixture(PathBuf);

impl Fixture {
    fn new(label: &str, scene: &str) -> Self {
        let root = std::env::temp_dir().join(format!("cc-eval-{label}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let config = demo_config_in(&root);
        let contents = fs::read_to_string(&config)
            .unwrap()
            .replace("viewer-walk.toml", scene);
        fs::write(config, contents).unwrap();
        Self(root)
    }

    fn command(&self, name: &str) -> Command {
        let mut cmd = Command::new(BIN);
        cmd.arg(self.0.join("demo.toml"))
            .arg("--csv")
            .arg(self.0.join(name));
        cmd
    }

    fn run(&self, name: &str, args: &[&str]) -> (String, String) {
        let result = self.command(name).args(args).output().unwrap();
        assert!(result.status.success(), "{result:?}");
        let read = |file: &str| fs::read_to_string(self.0.join(name).join(file)).unwrap();
        (read("summary.csv"), read("samples.csv"))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Fixture metadata contains no separators or quotes.
fn fields(csv: &str) -> HashMap<&str, &str> {
    let mut rows = csv.lines();
    let keys = rows.next().unwrap().split(',');
    let values = rows.next().unwrap().split(',');
    assert_eq!(keys.clone().count(), values.clone().count());
    assert!(rows.next().is_none());
    keys.zip(values).collect()
}

#[test]
fn repeated_seeded_exports_are_identical_and_agree_with_samples() {
    let fixture = Fixture::new("repeat", "random-walk.toml");
    let args = ["--frames", "200", "--thresholds", "0.03,0.1"];
    let (summary, samples) = fixture.run("first", &args);
    let second = fixture.run("second", &args);
    assert_eq!(summary, second.0);
    assert!(samples == second.1);
    let s = fields(&summary);
    assert_eq!(
        (s["scene"], s["seed"], s["route_seed"], s["frame_rate_hz"]),
        ("random-walk.toml", "42", "1", "200")
    );
    assert_eq!(s["verification"], "simulator-verified");
    assert!(!s.contains_key("within_1m_overall_pct"));
    let mut matched = 0;
    let mut within = 0;
    assert_eq!(samples.lines().count(), 201);
    for (index, line) in samples.lines().skip(1).enumerate() {
        let cells: Vec<_> = line.split(',').collect();
        assert_eq!(cells.len(), 16);
        assert_eq!(cells[1].parse::<usize>().unwrap(), index * 5_000_000);
        if cells[7] == "false" {
            assert!(cells[8..].iter().all(|v| v.is_empty()));
        } else {
            matched += 1;
            let distance = cells[15].parse::<f64>().unwrap();
            let xy = cells[13]
                .parse::<f64>()
                .unwrap()
                .hypot(cells[14].parse().unwrap());
            assert!((xy - distance).abs() < 1e-12);
            within += usize::from(distance <= 0.03);
        }
    }
    assert!(matched > 0 && matched < 200);
    assert_eq!(s["matched"], matched.to_string());
    assert_eq!(
        s["within_0.03m_matched_pct"].parse::<f64>().unwrap(),
        100. * within as f64 / matched as f64
    );
    assert_eq!(
        s["within_0.03m_overall_pct"].parse::<f64>().unwrap(),
        100. * within as f64 / 200.
    );
    assert!(!fixture.command("first").output().unwrap().status.success());
    assert_eq!(
        fs::read_to_string(fixture.0.join("first/summary.csv")).unwrap(),
        summary
    );
}

#[test]
fn no_matches_and_multi_mode_have_explicit_denominators() {
    let fixture = Fixture::new("multi", "walk.toml");
    let (summary, samples) = fixture.run("diagnostic", &["--multi", "--frames", "2"]);
    let s = fields(&summary);
    assert_eq!(
        (s["scene"], s["mode"]),
        ("two-occupants.toml", "multi-diagnostic")
    );
    assert_eq!(
        (s["expected"], s["missing"], s["warmup_missing"]),
        ("4", "4", "4")
    );
    assert_eq!(
        (
            s["rmse_m"],
            s["within_1m_matched_pct"],
            s["within_1m_overall_pct"]
        ),
        ("", "", "0")
    );
    assert_eq!(samples.lines().count(), 5);
}

#[test]
fn invalid_thresholds_are_rejected_before_export() {
    let fixture = Fixture::new("limits", "walk.toml");
    for value in ["", "0.5,", "bad", "-1", "NaN", "inf", "1,1.0"] {
        let out = fixture
            .command("invalid")
            .args(["--thresholds", value])
            .output()
            .unwrap();
        assert!(!out.status.success(), "{value}");
        assert!(!fixture.0.join("invalid").exists());
    }
}

fn baseline(scene: &str, frames: usize, min_coverage: f64, max_rmse: f64, max_gap: f64) {
    let fixture = Fixture::new(scene, scene);
    let (summary, _) = fixture.run("baseline", &[]);
    let s = fields(&summary);
    let number = |k: &str| s[k].parse::<f64>().unwrap();
    assert_eq!((s["mode"], s["scene"]), ("single-baseline", scene));
    assert_eq!(s["expected"], frames.to_string());
    let route = match scene {
        "walk-stop-walk.toml" => "1:2",
        "random-walk.toml" => "1:1",
        _ => "",
    };
    for (key, value) in [
        ("seed", "42"),
        ("route_seeds", route),
        ("frame_rate_hz", "200"),
        ("noise", "true"),
        ("attenuation", "true"),
        ("receiver", "rx1"),
        ("mapper", "PlanarMapper"),
        ("dimensions", "XY"),
        ("height_source", "scripted"),
        ("reflector_height_m", "1"),
        ("voxel_size_m", "0.5"),
        ("center_frequency_hz", "6025000000"),
        ("bandwidth_mhz", "160"),
        ("tone_sampling", "uniform:8"),
    ] {
        assert_eq!(s[key], value, "changed benchmark setting {key}");
    }
    for (prefix, expected) in [
        ("origin", [0., 0., 0.]),
        ("room", [5., 4., 2.5]),
        ("router", [0., 0., 1.]),
        ("rx0", [3., 0., 1.]),
        ("rx1", [3.02, 0., 1.]),
    ] {
        for (axis, value) in ["x", "y", "z"].into_iter().zip(expected) {
            let key = format!("{prefix}_{axis}_m");
            assert!((number(&key) - value).abs() < 1e-10, "{key}");
        }
    }
    for threshold in ["0.25", "0.5", "0.75", "1", "1.5", "2"] {
        assert!(s.contains_key(format!("within_{threshold}m_overall_pct").as_str()));
    }
    assert!(number("coverage_pct") >= min_coverage, "{summary}");
    assert!(number("rmse_m") <= max_rmse, "{summary}");
    assert!(number("longest_dropout_s") <= max_gap, "{summary}");
}

#[test]
fn walk_baseline() {
    baseline("walk.toml", 800, 78., 0.050, 0.85);
}

#[test]
fn viewer_walk_baseline() {
    baseline("viewer-walk.toml", 3600, 55., 0.030, 2.3);
}

#[test]
fn walk_stop_walk_baseline() {
    baseline("walk-stop-walk.toml", 12000, 41., 0.046, 31.);
}

#[test]
fn random_walk_baseline() {
    baseline("random-walk.toml", 12000, 80., 0.043, 3.1);
}

#[path = "evaluation/failures.rs"]
mod failures;
