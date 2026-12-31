use super::{Fixture, fields, fs};

impl Fixture {
    fn replace(&self, old: &str, new: &str) {
        let path = self.0.join("demo.toml");
        let config = fs::read_to_string(&path).unwrap();
        assert!(config.contains(old));
        fs::write(path, config.replace(old, new)).unwrap();
    }
}

#[test]
fn neither_csv_may_alias_either_log() {
    for log in ["alert_log.jsonl", "undelivered_log.jsonl"] {
        for csv in ["samples.csv", "summary.csv"] {
            let f = Fixture::new("overlap", "walk.toml");
            f.replace(log, &format!("sub/../report/{csv}"));
            let result = f.command("report").output().unwrap();
            assert!(!result.status.success());
            assert!(
                String::from_utf8_lossy(&result.stderr).contains("conflicts"),
                "{result:?}"
            );
            assert!(!f.0.join("report").join(csv).exists());
        }
    }
}

#[cfg(unix)]
#[test]
fn symlinked_directory_and_hard_linked_logs_are_rejected() {
    let f = Fixture::new("links", "walk.toml");
    fs::create_dir(f.0.join("reports")).unwrap();
    std::os::unix::fs::symlink(f.0.join("reports"), f.0.join("alias")).unwrap();
    f.replace("alert_log.jsonl", "alias/summary.csv");
    assert!(!f.command("reports").output().unwrap().status.success());
    f.replace("alias/summary.csv", "alert_log.jsonl");
    let log = f.0.join("alert_log.jsonl");
    fs::write(&log, "original").unwrap();
    fs::hard_link(&log, f.0.join("undelivered_log.jsonl")).unwrap();
    assert!(!f.command("reports").output().unwrap().status.success());
    assert_eq!(fs::read_to_string(log).unwrap(), "original");
}

#[test]
fn invalid_rate_leaves_no_partial_files_and_can_retry() {
    let f = Fixture::new("retry", "walk.toml");
    f.replace("frame_rate_hz = 200", "frame_rate_hz = 0");
    let output = f.command("report").output().unwrap();
    assert!(!output.status.success());
    assert_eq!(fs::read_dir(f.0.join("report")).unwrap().count(), 0);
    f.replace("frame_rate_hz = 0", "frame_rate_hz = 200");
    let (summary, _) = f.run("report", &["--frames", "1"]);
    assert_eq!(fields(&summary)["frames"], "1");
}

#[test]
fn zero_frames_and_empty_rooms_have_no_accuracy_denominator() {
    let f = Fixture::new("empty", "walk.toml");
    let (summary, samples) = f.run("zero", &["--frames", "0"]);
    assert_eq!(samples.lines().count(), 1);
    let s = fields(&summary);
    assert_eq!(
        (s["frames"], s["height_source"], s["coverage_pct"]),
        ("0", "unavailable", "")
    );
    let path = f.0.join("empty.toml");
    fs::write(&path, "duration_ms = 100\noccupants = []").unwrap();
    let config = fs::read_to_string(f.0.join("demo.toml")).unwrap();
    let scene = config.lines().find(|s| s.starts_with("scene =")).unwrap();
    f.replace(scene, &format!("scene = '{}'", path.display()));
    let (summary, samples) = f.run("empty", &[]);
    let s = fields(&summary);
    assert_eq!(
        (s["mode"], s["expected"], s["frames"]),
        ("empty", "0", "20")
    );
    assert_eq!((s["mean_m"], s["within_1m_overall_pct"]), ("", ""));
    assert_eq!(samples.lines().count(), 1);
}

#[test]
fn noise_seed_changes_observations_without_changing_the_route() {
    let f = Fixture::new("noise", "random-walk.toml");
    let (a, first) = f.run("first", &["--frames", "200"]);
    f.replace("seed = 42", "seed = 43");
    let (b, second) = f.run("second", &["--frames", "200"]);
    assert_eq!(fields(&a)["trajectory_id"], fields(&b)["trajectory_id"]);
    assert_ne!(fields(&a)["seed"], fields(&b)["seed"]);
    assert!(first != second);
}
