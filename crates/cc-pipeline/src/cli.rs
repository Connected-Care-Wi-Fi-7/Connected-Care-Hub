//! Headless runner options.
use anyhow::{Context, Result, bail};
use std::path::PathBuf;

const USAGE: &str =
    "usage: cc-pipeline <plugins.toml> [--frames N] [--multi] [--thresholds M,M,...] [--csv DIR]";

pub(super) struct Args {
    pub(super) path: PathBuf,
    pub(super) frames: Option<u64>,
    pub(super) multi: bool,
    pub(super) thresholds: Option<Vec<f64>>,
    pub(super) csv: Option<PathBuf>,
}

pub(super) fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args> {
    let mut thresholds = None;
    let mut csv = None;
    let mut path = None;
    let mut frames = None;
    let mut multi = false;
    while let Some(arg) = args.next() {
        if arg == "--multi" {
            anyhow::ensure!(!multi, "duplicate --multi");
            multi = true;
        } else if arg == "--thresholds" {
            anyhow::ensure!(thresholds.is_none(), "duplicate --thresholds");
            let mut limits = Vec::new();
            for raw in args.next().context(USAGE)?.split(',') {
                let limit: f64 = raw
                    .trim()
                    .parse()
                    .context("expected comma-separated distances in metres")?;
                anyhow::ensure!(
                    limit.is_finite() && limit >= 0. && !limits.contains(&limit),
                    "thresholds must be distinct, finite, non-negative distances in metres"
                );
                limits.push(limit);
            }
            thresholds = Some(limits);
        } else if arg == "--csv" {
            anyhow::ensure!(csv.is_none(), "duplicate --csv");
            csv = Some(PathBuf::from(
                args.next()
                    .filter(|v| !v.starts_with("--"))
                    .context(USAGE)?,
            ));
        } else if arg == "--frames" {
            anyhow::ensure!(frames.is_none(), "duplicate --frames");
            let value = args.next().context(USAGE)?;
            frames = Some(
                value
                    .parse()
                    .with_context(|| format!("invalid frame count {value:?}; {USAGE}"))?,
            );
        } else if path.is_none() && !arg.starts_with("--") {
            path = Some(PathBuf::from(arg));
        } else {
            bail!("unexpected argument {arg:?}; {USAGE}");
        }
    }
    Ok(Args {
        path: path.context(USAGE)?,
        frames,
        multi,
        thresholds,
        csv,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_duplicate_options_and_missing_values() {
        for args in [
            "file --multi --multi",
            "file --frames 1 --frames 2",
            "file --thresholds 1 --thresholds 2",
            "file --csv a --csv b",
            "file --csv --multi",
            "file --thresholds",
            "--unknown",
        ] {
            assert!(
                parse_args(args.split_whitespace().map(str::to_owned)).is_err(),
                "{args}"
            );
        }
    }
}
