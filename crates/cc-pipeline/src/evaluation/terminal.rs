use super::Run;
use cc_pipeline::accuracy::EvaluationReport;
impl Run {
    pub(crate) fn print(&self, report: &EvaluationReport) {
        println!(
            "Scene: {} | {} Hz | noise seed {} | route seeds (id:seed) {} | receiver {} | reflector {:.3} m",
            self.scene,
            self.hz,
            self.seed,
            if self.route_seeds.is_empty() {
                "N/A".to_owned()
            } else {
                self.route_seeds()
            },
            self.receiver,
            self.reflector
        );
        println!(
            "3D error unavailable ({} height). Distances use XY only.",
            self.height_source()
        );
        if let Some(c) = &report.coverage {
            println!(
                "Matched {} of {} expected occupant observations ({} missing)",
                c.matched, c.expected, c.missing
            );
            println!(
                "Coverage: {:.2}% | Loss: {:.2}% (including {} warm-up misses)",
                c.coverage_pct, c.loss_pct, c.warmup_missing
            );
            println!(
                "Longest dropout after warm-up: {:.3} s ({} frames)",
                c.longest_dropout_frames as f64 / self.hz as f64,
                c.longest_dropout_frames
            );
        }
        if let Some(s) = &report.horizontal {
            println!(
                "Horizontal position error: mean {:.3} m, median {:.3} m, SD {:.3} m, RMSE {:.3} m, p95 {:.3} m, max {:.3} m",
                s.mean_m, s.median_m, s.sd_m, s.rmse_m, s.p95_m, s.max_m
            );
        }
        if let Some((x, y)) = report.bias_m {
            println!("Mean signed error: X {x:+.3} m, Y {y:+.3} m");
        }
        for t in &report.thresholds {
            let percent =
                |p: Option<f64>| p.map_or_else(|| "N/A".to_owned(), |v| format!("{v:.2}%"));
            println!(
                "Within {} m: {} of matched estimates | Within {} m overall: {} of expected observations",
                t.limit_m,
                percent(t.matched_pct),
                t.limit_m,
                percent(t.overall_pct)
            );
        }
    }
}
