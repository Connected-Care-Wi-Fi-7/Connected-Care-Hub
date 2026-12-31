//! Reserve no final CSV names until the complete run has been written.
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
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

#[cfg(test)]
mod tests {
    #[test]
    fn reject_duplicate_logs() {
        let path = std::path::Path::new("Cargo.toml");
        assert!(super::validate([path, path], None).is_err());
    }
}
