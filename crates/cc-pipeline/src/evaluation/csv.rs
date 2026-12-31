//! Stream samples during replay and write the aggregate summary on completion.
use super::{Run, optional, output::Staging};
use anyhow::Result;
use cc_pipeline::{
    HeightSource,
    accuracy::{EvaluationReport, Observation},
};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

fn escape(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

pub(crate) struct Export {
    samples: BufWriter<File>,
    summary: File,
    stage: Staging,
}

impl Export {
    pub(crate) fn create(dir: &Path) -> Result<Self> {
        let (stage, samples, summary) = Staging::create(dir)?;
        let mut samples = BufWriter::new(samples);
        writeln!(
            samples,
            "frame,timestamp_ns,occupant_id,true_x_m,true_y_m,true_z_m,warmup,matched,track_id,estimated_x_m,estimated_y_m,estimated_z_m,height_source,dx_m,dy_m,error_m"
        )?;
        Ok(Self {
            samples,
            summary,
            stage,
        })
    }

    pub(crate) fn record(
        &mut self,
        seq: u64,
        warmup: bool,
        source: HeightSource,
        rows: &[Observation<'_>],
    ) -> Result<()> {
        for row in rows {
            let t = row.truth;
            write!(
                self.samples,
                "{seq},{},{},{},{},{},{warmup},",
                t.timestamp,
                t.id,
                t.position.x,
                t.position.y,
                optional(t.position.z)
            )?;
            if let Some(pair) = &row.matched {
                let e = pair.estimate;
                writeln!(
                    self.samples,
                    "true,{},{},{},{},{source:?},{},{},{}",
                    e.id,
                    e.position.x,
                    e.position.y,
                    optional(e.position.z),
                    pair.dx,
                    pair.dy,
                    pair.distance
                )?;
            } else {
                writeln!(self.samples, "false,,,,,,,,")?;
            }
        }
        Ok(())
    }

    pub(crate) fn finish(
        mut self,
        run: &Run,
        frames: u64,
        report: &EvaluationReport,
    ) -> Result<()> {
        self.samples.flush()?;
        let mut fields = vec![
            ("verification".to_owned(), "simulator-verified".to_owned()),
            ("scene".into(), run.scene.clone()),
            ("frames".into(), frames.to_string()),
            ("seed".into(), run.seed.to_string()),
            ("frame_rate_hz".into(), run.hz.to_string()),
            ("route_seeds".into(), run.route_seeds()),
            ("receiver".into(), run.receiver.clone()),
            ("reflector_height_m".into(), run.reflector.to_string()),
            ("height_source".into(), run.height_source().into()),
            ("dimensions".into(), "XY".into()),
        ];
        for t in &report.thresholds {
            fields.push((
                format!("within_{}m_matched_pct", t.limit_m),
                optional(t.matched_pct),
            ));
            fields.push((
                format!("within_{}m_overall_pct", t.limit_m),
                optional(t.overall_pct),
            ));
        }
        writeln!(
            self.summary,
            "{}",
            fields
                .iter()
                .map(|(k, _)| k.as_str())
                .collect::<Vec<_>>()
                .join(",")
        )?;
        writeln!(
            self.summary,
            "{}",
            fields
                .iter()
                .map(|(_, v)| escape(v))
                .collect::<Vec<_>>()
                .join(",")
        )?;
        self.summary.flush()?;
        self.samples.get_ref().sync_all()?;
        self.summary.sync_all()?;
        self.stage.publish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_with_separators_is_quoted() {
        assert_eq!(escape("a,b"), "\"a,b\"");
        assert_eq!(escape("a\"b"), "\"a\"\"b\"");
        assert_eq!(escape("a\nb"), "\"a\nb\"");
    }
}
