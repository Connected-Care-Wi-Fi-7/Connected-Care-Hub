//! Headless runner options.
use anyhow::{Context, Result, bail};
use std::path::PathBuf;

const USAGE: &str = "usage: cc-pipeline <plugins.toml> [--frames N] [--multi]";

pub(super) struct Args {
    pub(super) path: PathBuf,
    pub(super) frames: Option<u64>,
    pub(super) multi: bool,
}

pub(super) fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args> {
    let mut path = None;
    let mut frames = None;
    let mut multi = false;
    while let Some(arg) = args.next() {
        if arg == "--multi" {
            anyhow::ensure!(!multi, "duplicate --multi");
            multi = true;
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
            "--unknown",
        ] {
            assert!(
                parse_args(args.split_whitespace().map(str::to_owned)).is_err(),
                "{args}"
            );
        }
    }
}
