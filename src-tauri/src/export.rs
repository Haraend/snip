//! Running an export: passes, the size check for size goals (re-encode lower until it fits),
//! hardware-to-software fallback, moving the result into place, cleanup on failure/cancel.

use serde::Serialize;
use std::path::{Path, PathBuf};
use tokio::sync::watch;

use crate::plan::{self, Caps, ExportOptions, Format, Goal, Piece, Plan};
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
    /// 1-based file being made, of `items` (several files in one job).
    pub item: usize,
    pub items: usize,
}

/// What to export from: one file, or pieces of one or more files joined into one output.
pub enum Source<'a> {
    One { input: &'a Path, probe: &'a Probe },
    Join { pieces: &'a [Piece], probes: &'a [Probe] },
}

impl Source<'_> {
    pub fn build(&self, opts: &ExportOptions, caps: &Caps) -> Result<Plan, String> {
        match self {
            Source::One { probe, .. } => plan::build(probe, opts, caps),
            Source::Join { pieces, probes } => plan::build_join(pieces, &probes.iter().collect::<Vec<_>>(), opts, caps),
        }
    }

    /// The path `Plan::argv` is given (a join carries its own inputs).
    fn input(&self) -> &Path {
        match self {
            Source::One { input, .. } => input,
            Source::Join { pieces, .. } => &pieces[0].input,
        }
    }
}

/// `<stem>-1`, `<stem>-2`, … for the files of one job.
pub fn numbered_stem(stem: &str, n: usize) -> String {
    format!("{stem}-{n}")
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
    ExportProgress { percent, speed: t.speed, eta: t.speed.map(|s| remaining / s), stage: stage.to_string(), item: 1, items: 1 }
}

/// The next attempt after an output of `size` bytes overshot `target`.
pub fn shrink(plan: &Plan, opts: &mut ExportOptions, src: &Source, caps: &Caps, size: u64, target: u64) -> Result<Plan, String> {
    let ratio = target as f64 / size as f64 * 0.97;
    if opts.format == Format::Gif {
        opts.gif_step += 1;
        return src.build(opts, caps);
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
            src.build(opts, caps)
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
pub fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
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
    cancel: watch::Receiver<bool>,
    on: &mut (dyn FnMut(ExportProgress) + Send),
) -> Result<Outcome, RunError> {
    run_source(ffmpeg, caps, &Source::One { input, probe }, opts, out_dir, stem, work, cancel, on).await
}

/// Join `pieces` (probed as `probes`, same order) into one output. See `plan::build_join`.
#[allow(clippy::too_many_arguments)]
pub async fn run_join(
    ffmpeg: &Path,
    caps: &Caps,
    pieces: &[Piece],
    probes: &[Probe],
    opts: &ExportOptions,
    out_dir: &Path,
    stem: &str,
    work: &Path,
    cancel: watch::Receiver<bool>,
    on: &mut (dyn FnMut(ExportProgress) + Send),
) -> Result<Outcome, RunError> {
    if pieces.is_empty() || pieces.len() != probes.len() {
        return Err(RunError::msg("Add at least one piece"));
    }
    run_source(ffmpeg, caps, &Source::Join { pieces, probes }, opts, out_dir, stem, work, cancel, on).await
}

/// What a job of several files made, and what stopped it.
pub struct BatchResult {
    pub outcomes: Vec<Outcome>,
    /// 0-based index of the item that failed or was cancelled (stops the job).
    pub stopped: Option<(usize, RunError)>,
    /// Items that failed while the job went on: (0-based index, message).
    pub failed: Vec<(usize, String)>,
}

/// One output of a batch: a range of one file. A probe that failed is reported as that item's failure.
pub struct BatchItem<'a> {
    pub input: &'a Path,
    pub probe: Result<&'a Probe, String>,
    pub start: f64,
    pub end: f64,
    pub stem: String,
    /// This item's own speed and volume; `None` takes the job's.
    pub speed: Option<f64>,
    pub volume: Option<f64>,
}

/// One output per item, one after another, as a single job. Each file meets the size goal on its
/// own. Files already made stay when the job stops. With `keep_going` an item that fails is
/// recorded in `failed` and the rest continue; otherwise the first failure stops the job.
/// Cancelling always stops it.
#[allow(clippy::too_many_arguments)]
pub async fn run_items(
    ffmpeg: &Path,
    caps: &Caps,
    items: &[BatchItem<'_>],
    opts: &ExportOptions,
    out_dir: &Path,
    work: &Path,
    keep_going: bool,
    cancel: watch::Receiver<bool>,
    on: &mut (dyn FnMut(ExportProgress) + Send),
) -> BatchResult {
    let count = items.len();
    let mut outcomes = Vec::new();
    let mut failed = Vec::new();
    let mut stopped = None;
    for (i, item) in items.iter().enumerate() {
        let r = match &item.probe {
            Err(e) => Err(RunError::msg(e.clone())),
            Ok(probe) => {
                let o = ExportOptions { start: item.start, end: item.end, playback_speed: item.speed.or(opts.playback_speed), volume: item.volume.or(opts.volume), ..opts.clone() };
                let mut tag = |mut p: ExportProgress| {
                    (p.item, p.items) = (i + 1, count);
                    on(p);
                };
                run(ffmpeg, caps, item.input, probe, &o, out_dir, &item.stem, &work.join(i.to_string()), cancel.clone(), &mut tag).await
            }
        };
        match r {
            Ok(out) => outcomes.push(out),
            Err(RunError::Failed { message, .. }) if keep_going => failed.push((i, message)),
            Err(e) => {
                stopped = Some((i, e));
                break;
            }
        }
    }
    let _ = std::fs::remove_dir_all(work);
    BatchResult { outcomes, stopped, failed }
}

/// A range of one file with its own speed and volume.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub speed: Option<f64>,
    pub volume: Option<f64>,
}

/// One output per range of `input` (`<stem>-1`, `<stem>-2`, …); the first failure stops the job.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub async fn run_batch(
    ffmpeg: &Path,
    caps: &Caps,
    input: &Path,
    probe: &Probe,
    opts: &ExportOptions,
    ranges: &[(f64, f64)],
    out_dir: &Path,
    stem: &str,
    work: &Path,
    cancel: watch::Receiver<bool>,
    on: &mut (dyn FnMut(ExportProgress) + Send),
) -> BatchResult {
    let segments: Vec<Segment> = ranges.iter().map(|(start, end)| Segment { start: *start, end: *end, speed: None, volume: None }).collect();
    run_segments(ffmpeg, caps, input, probe, opts, &segments, out_dir, stem, work, cancel, on).await
}

/// Like `run_batch`, each range with its own speed and volume.
#[allow(clippy::too_many_arguments)]
pub async fn run_segments(
    ffmpeg: &Path,
    caps: &Caps,
    input: &Path,
    probe: &Probe,
    opts: &ExportOptions,
    ranges: &[Segment],
    out_dir: &Path,
    stem: &str,
    work: &Path,
    cancel: watch::Receiver<bool>,
    on: &mut (dyn FnMut(ExportProgress) + Send),
) -> BatchResult {
    let items: Vec<BatchItem> = ranges
        .iter()
        .enumerate()
        .map(|(i, r)| BatchItem { input, probe: Ok(probe), start: r.start, end: r.end, stem: numbered_stem(stem, i + 1), speed: r.speed, volume: r.volume })
        .collect();
    run_items(ffmpeg, caps, &items, opts, out_dir, work, false, cancel, on).await
}

/// Stream-copy join: cut each piece to a temp file, then concatenate. Progress is shared out
/// evenly between the cuts and the concatenation.
async fn run_copy_join(
    ffmpeg: &Path,
    plan: &Plan,
    input: &Path,
    tmp: &Path,
    work: &Path,
    cancel: &mut watch::Receiver<bool>,
    on: &mut (dyn FnMut(ExportProgress) + Send),
) -> Result<(), RunError> {
    std::fs::write(work.join(plan::CONCAT_LIST), plan.concat_list()).map_err(|e| RunError::msg(format!("Cannot write in the work folder: {e}")))?;
    let runs = plan.argv(input, tmp);
    let n = runs.len();
    for (i, args) in runs.iter().enumerate() {
        let (len, stage) = if i + 1 < n { (plan.cut_length(i), "Copying") } else { (plan.length, "Joining") };
        run_ffmpeg(ffmpeg, args, work, cancel, &mut |t| {
            let mut p = attempt_progress(&t, len, 0, 1, stage);
            p.percent = (i as f64 + p.percent) / n as f64;
            on(p);
        })
        .await?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn run_source(
    ffmpeg: &Path,
    caps: &Caps,
    src: &Source<'_>,
    opts: &ExportOptions,
    out_dir: &Path,
    stem: &str,
    work: &Path,
    mut cancel: watch::Receiver<bool>,
    on: &mut (dyn FnMut(ExportProgress) + Send),
) -> Result<Outcome, RunError> {
    let input = src.input();
    let mut opts = opts.clone();
    let mut plan = src.build(&opts, caps).map_err(RunError::msg)?;
    let target = plan.target_bytes;
    let _ = std::fs::remove_dir_all(work);
    let result = async {
        std::fs::create_dir_all(work).map_err(|e| RunError::msg(format!("Cannot create a work folder: {e}")))?;
        let mut note = None;
        let mut retries = 0u32;
        let mut skip_first_pass = false;
        let size = loop {
            let tmp = work.join(format!("output.{}", plan.ext));
            if plan.is_copy_join() {
                run_copy_join(ffmpeg, &plan, input, &tmp, work, &mut cancel, on).await?;
                break std::fs::metadata(&tmp).map(|m| m.len()).map_err(|e| RunError::msg(format!("No output was written: {e}")))?;
            }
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
                        plan = src.build(&opts, caps).map_err(RunError::msg)?;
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
                    plan = shrink(&plan, &mut opts, src, caps, size, t).map_err(RunError::msg)?;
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
