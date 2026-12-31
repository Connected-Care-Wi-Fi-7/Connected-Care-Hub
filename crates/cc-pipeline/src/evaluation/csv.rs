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
        writeln!(
            self.summary,
            "verification,frames,seed,frame_rate_hz,expected,matched,rmse_m"
        )?;
        let coverage = report.coverage.as_ref();
        writeln!(
            self.summary,
            "simulator-verified,{frames},{},{},{},{},{}",
            run.seed,
            run.hz,
            coverage.map_or(0, |c| c.expected),
            coverage.map_or(0, |c| c.matched),
            optional(report.horizontal.map(|s| s.rmse_m))
        )?;
        self.summary.flush()?;
        self.samples.get_ref().sync_all()?;
        self.summary.sync_all()?;
        self.stage.publish()
    }
}
