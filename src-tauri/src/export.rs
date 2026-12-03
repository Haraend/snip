//! Running an export: passes, the size check for size goals (re-encode lower until it fits),
//! hardware-to-software fallback, moving the result into place, cleanup on failure/cancel.

use serde::Serialize;
use std::path::{Path, PathBuf};
use tokio::sync::watch;

use crate::plan::{self, Caps, ExportOptions, Format, Goal, Plan};
use crate::probe::Probe;
use crate::proc::{run_ffmpeg, RunError, Tick};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExportProgress {
    /// 0..1 of the current attempt.
    pub percent: f64,
    pub speed: Option<f64>,
    /// Seconds remaining in the current attempt.
    pub eta: Option<f64>,
    pub stage: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub output: PathBuf,
    pub size: u64,
    pub length: f64,
    pub encoder: String,
    /// Extra encodes needed to get under the size goal.
    pub retries: u32,
    /// Something the user should know (e.g. the GPU encoder failed and the CPU was used).
    pub note: Option<String>,
}

const MAX_RETRIES: u32 = 4;

/// Map a tick of run `pass` (0-based) of `passes` onto progress for the attempt.
pub fn attempt_progress(t: &Tick, length: f64, pass: usize, passes: usize, stage: &str) -> ExportProgress {
    let passes = passes.max(1);
    let done = if length > 0.0 { (t.out_time / length).clamp(0.0, 1.0) } else { 0.0 };
    let percent = (pass as f64 + done) / passes as f64;
    let remaining = ((1.0 - done) + (passes - pass - 1) as f64) * length;
    ExportProgress { percent, speed: t.speed, eta: t.speed.map(|s| remaining / s), stage: stage.to_string() }
}

/// The next attempt after an output of `size` bytes overshot `target`.
pub fn shrink(plan: &Plan, opts: &mut ExportOptions, probe: &Probe, caps: &Caps, size: u64, target: u64) -> Result<Plan, String> {
    let ratio = target as f64 / size as f64 * 0.97;
    if opts.format == Format::Gif {
        opts.gif_step += 1;
        return plan::build(probe, opts, caps);
    }
    match plan.video_bps() {
        Some(v) => {
            let a = plan.audio_bps() as f64;
            let new_v = (v as f64 + a) * ratio - a;
            if new_v < 32_000.0 {
                return Err("Could not get the video small enough".into());
            }
            Ok(plan.with_video_bps(new_v as u64))
        }
        None => {
            // Audio-only: ask for a proportionally smaller budget.
            if let Goal::Size { mb } = opts.goal {
                opts.goal = Goal::Size { mb: mb * ratio };
            }
            plan::build(probe, opts, caps)
        }
    }
}

fn stage_for(plan: &Plan, pass: usize, retry: u32) -> String {
    if retry > 0 {
        return format!("Re-encoding to fit ({})", retry + 1);
    }
    match (plan.passes(), pass) {
        (2, 0) => "Analyzing".into(),
        _ if plan.ext == "gif" => "Making GIF".into(),
        _ if plan.summary.action == "Stream copy" => "Copying".into(),
        _ => "Encoding".into(),
    }
}

/// Move `from` to `to`, copying when they are on different drives.
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to)?;
    std::fs::remove_file(from)
}

/// Run a whole export. `work` is a fresh per-job directory (passlogs, partial output); it is
/// removed afterwards whatever happens. The output appears in `out_dir` only when complete.
#[allow(clippy::too_many_arguments)]
pub async fn run(
    ffmpeg: &Path,
    caps: &Caps,
    input: &Path,
    probe: &Probe,
    opts: &ExportOptions,
    out_dir: &Path,
    stem: &str,
    work: &Path,
    mut cancel: watch::Receiver<bool>,
    on: &mut (dyn FnMut(ExportProgress) + Send),
) -> Result<Outcome, RunError> {
    let mut opts = opts.clone();
    let mut plan = plan::build(probe, &opts, caps).map_err(RunError::msg)?;
    let target = plan.target_bytes;
    let _ = std::fs::remove_dir_all(work);
    let result = async {
        std::fs::create_dir_all(work).map_err(|e| RunError::msg(format!("Cannot create a work folder: {e}")))?;
        let mut note = None;
        let mut retries = 0u32;
        let mut skip_first_pass = false;
        let size = loop {
            let tmp = work.join(format!("output.{}", plan.ext));
            let argvs = plan.argv(input, &tmp);
            let n = argvs.len();
            let mut failed = None;
            for (i, args) in argvs.iter().enumerate() {
                // Retries of a two-pass encode reuse the first pass's stats.
                if skip_first_pass && i == 0 && n == 2 {
                    continue;
                }
                let stage = stage_for(&plan, i, retries);
                let length = plan.length;
                let r = run_ffmpeg(ffmpeg, args, work, &mut cancel, &mut |t| on(attempt_progress(&t, length, i, n, &stage))).await;
                if let Err(e) = r {
                    failed = Some(e);
                    break;
                }
            }
            if let Some(e) = failed {
                match e {
                    RunError::Failed { message, .. } if plan.is_hardware() => {
                        // Drivers can fail mid-job; the CPU encoder always works.
                        note = Some(format!("The GPU encoder failed ({message}); used the CPU instead"));
                        opts.gpu = false;
                        plan = plan::build(probe, &opts, caps).map_err(RunError::msg)?;
                        skip_first_pass = false;
                        continue;
                    }
                    other => return Err(other),
                }
            }
            let size = std::fs::metadata(&tmp).map(|m| m.len()).map_err(|e| RunError::msg(format!("No output was written: {e}")))?;
            if size == 0 {
                return Err(RunError::msg("ffmpeg wrote an empty file"));
            }
            match target {
                Some(t) if size > t => {
                    retries += 1;
                    if retries > MAX_RETRIES {
                        return Err(RunError::msg(format!(
                            "Could not get under {:.1} MB (last try {:.2} MB); try a shorter range or a lower resolution",
                            t as f64 / 1e6,
                            size as f64 / 1e6
                        )));
                    }
                    let gif = opts.format == Format::Gif;
                    plan = shrink(&plan, &mut opts, probe, caps, size, t).map_err(RunError::msg)?;
                    skip_first_pass = !gif && plan.passes() == 2;
                    let _ = std::fs::remove_file(&tmp);
                }
                _ => break size,
            }
        };
        std::fs::create_dir_all(out_dir).map_err(|e| RunError::msg(format!("Cannot create {}: {e}", out_dir.display())))?;
        let output = plan::unique_path(out_dir, stem, plan.ext, |p| p.exists());
        move_file(&work.join(format!("output.{}", plan.ext)), &output).map_err(|e| RunError::msg(format!("Cannot save {}: {e}", output.display())))?;
        let encoder = match &plan.encoder {
            Some(e) => format!("{} ({})", e, plan::encoder_label(e)),
            None => plan.summary.encoder.clone(),
        };
        Ok(Outcome { output, size, length: plan.length, encoder, retries, note })
    }
    .await;
    let _ = std::fs::remove_dir_all(work);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_mapping_and_eta() {
        let t = Tick { out_time: 5.0, speed: Some(2.0), size: None, end: false };
        let p = attempt_progress(&t, 10.0, 0, 2, "Analyzing");
        assert_eq!(p.percent, 0.25);
        assert_eq!(p.eta, Some((5.0 + 10.0) / 2.0));
        let p = attempt_progress(&t, 10.0, 1, 2, "Encoding");
        assert_eq!((p.percent, p.eta, p.stage.as_str()), (0.75, Some(2.5), "Encoding"));
        let over = Tick { out_time: 12.0, ..t };
        assert_eq!(attempt_progress(&over, 10.0, 0, 1, "").percent, 1.0);
    }
}
