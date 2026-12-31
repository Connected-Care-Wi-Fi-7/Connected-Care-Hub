//! Reserve no final CSV names until the complete run has been written.
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

fn destination(path: &Path) -> Result<PathBuf> {
    match fs::symlink_metadata(path) {
        Ok(_) => path
            .canonicalize()
            .with_context(|| format!("invalid destination {}", path.display())),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let parent = path.parent().context("output needs a parent directory")?;
            let parent = if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            };
            fs::create_dir_all(parent)?;
            Ok(parent
                .canonicalize()?
                .join(path.file_name().context("output needs a file name")?))
        }
        Err(e) => Err(e.into()),
    }
}

fn aliases(a: &Path, b: &Path) -> bool {
    if a == b || a.as_os_str().eq_ignore_ascii_case(b.as_os_str()) {
        return true;
    }
    #[cfg(unix)]
    if let (Ok(x), Ok(y)) = (a.metadata(), b.metadata()) {
        use std::os::unix::fs::MetadataExt;
        return (x.dev(), x.ino()) == (y.dev(), y.ino());
    }
    false
}

/// Check both log destinations and, if requested, the two new CSV files.
pub(crate) fn validate(logs: [&Path; 2], csv: Option<&Path>) -> Result<()> {
    let logs = [destination(logs[0])?, destination(logs[1])?];
    ensure!(
        !aliases(&logs[0], &logs[1]),
        "alert and undelivered logs must have distinct destinations"
    );
    if let Some(dir) = csv {
        fs::create_dir_all(dir)?;
        let dir = dir.canonicalize()?;
        for name in ["samples.csv", "summary.csv"] {
            let path = dir.join(name);
            ensure!(
                !logs
                    .iter()
                    .any(|log| aliases(log, &path) || log.starts_with(&path)),
                "CSV destination {} conflicts with an alert log",
                path.display()
            );
            ensure!(
                matches!(fs::symlink_metadata(&path), Err(e) if e.kind() == ErrorKind::NotFound),
                "CSV output already exists or is inaccessible: {}",
                path.display()
            );
        }
    }
    Ok(())
}

/// A private directory on the destination filesystem. Only its own files are removed.
pub(super) struct Staging {
    root: PathBuf,
    dir: PathBuf,
}

impl Staging {
    pub(super) fn create(dir: &Path) -> Result<(Self, File, File)> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = dir.canonicalize()?;
        let dir = loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = root.join(format!(".evaluation-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => break path,
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        };
        let stage = Self { root, dir };
        let samples = File::create_new(stage.dir.join("samples.csv"))?;
        let summary = File::create_new(stage.dir.join("summary.csv"))?;
        Ok((stage, samples, summary))
    }

    // Hard links publish complete files without replacing concurrent output.
    // Summary appears last and marks a completed run.
    pub(super) fn publish(&self) -> Result<()> {
        let samples = self.root.join("samples.csv");
        fs::hard_link(self.dir.join("samples.csv"), &samples).context("publishing samples.csv")?;
        if let Err(error) =
            fs::hard_link(self.dir.join("summary.csv"), self.root.join("summary.csv"))
        {
            fs::remove_file(samples).context("rolling back samples.csv")?;
            return Err(error).context("publishing summary.csv");
        }
        Ok(())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        for name in ["samples.csv", "summary.csv"] {
            let _ = fs::remove_file(self.dir.join(name));
        }
        let _ = fs::remove_dir(&self.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn interrupted_samples_and_publish_conflicts_leave_no_partial_export() {
        let dir = std::env::temp_dir().join(format!("cc-staging-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        {
            let (_stage, mut samples, _summary) = Staging::create(&dir).unwrap();
            writeln!(samples, "unfinished").unwrap();
            assert!(!dir.join("samples.csv").exists());
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        for name in ["samples.csv", "summary.csv"] {
            let path = dir.join(name);
            {
                let (stage, _samples, _summary) = Staging::create(&dir).unwrap();
                fs::write(&path, "concurrent result").unwrap();
                assert!(stage.publish().is_err());
            }
            assert_eq!(fs::read_to_string(&path).unwrap(), "concurrent result");
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
}
