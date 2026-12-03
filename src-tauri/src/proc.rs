//! Spawning ffmpeg/ffprobe, parsing `-progress pipe:1`, cancellation.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::watch;

/// A child-process command that never opens a console window on Windows and dies with its handle.
/// Arguments are passed as `OsStr` straight to the process (no shell), so paths with spaces,
/// non-ASCII characters or quotes need no escaping.
pub fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

// ---------- progress parsing ----------

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tick {
    /// Seconds of output written so far.
    pub out_time: f64,
    pub speed: Option<f64>,
    pub size: Option<u64>,
    pub end: bool,
}

/// Incremental parser for ffmpeg's `key=value` progress blocks.
#[derive(Debug, Default)]
pub struct ProgressParser {
    out_us: Option<u64>,
    has_us: bool,
    speed: Option<f64>,
    size: Option<u64>,
}

impl ProgressParser {
    /// Feed one line; returns a tick at the end of each block.
    pub fn feed(&mut self, line: &str) -> Option<Tick> {
        let (k, v) = line.trim().split_once('=')?;
        let v = v.trim();
        match k {
            // Both are microseconds (out_time_ms is misnamed in ffmpeg); prefer the _us key.
            "out_time_us" => {
                self.has_us = true;
                if let Ok(x) = v.parse() {
                    self.out_us = Some(x);
                }
            }
            "out_time_ms" if !self.has_us => {
                if let Ok(x) = v.parse() {
                    self.out_us = Some(x);
                }
            }
            "speed" => {
                if let Ok(x) = v.trim_end_matches('x').trim().parse::<f64>() {
                    self.speed = (x > 0.0).then_some(x);
                }
            }
            "total_size" => {
                if let Ok(x) = v.parse() {
                    self.size = Some(x);
                }
            }
            "progress" => {
                return Some(Tick {
                    out_time: self.out_us.unwrap_or(0) as f64 / 1e6,
                    speed: self.speed,
                    size: self.size,
                    end: v == "end",
                })
            }
            _ => {}
        }
        None
    }
}

// ---------- running ----------

#[derive(Debug, Clone, PartialEq)]
pub enum RunError {
    Cancelled,
    /// Short message plus the stderr tail.
    Failed { message: String, log: String },
}

impl RunError {
    pub fn msg(m: impl Into<String>) -> Self {
        RunError::Failed { message: m.into(), log: String::new() }
    }
}

/// Picks the most telling line from ffmpeg's stderr.
pub fn error_headline(tail: &[String]) -> String {
    let lines: Vec<&str> = tail.iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
    let key = ["error", "invalid", "no such", "not found", "unable", "failed", "denied", "cannot", "unknown", "does not"];
    lines
        .iter()
        .rev()
        .find(|l| {
            let lc = l.to_lowercase();
            key.iter().any(|k| lc.contains(k)) && !lc.starts_with("conversion failed")
        })
        .or(lines.last())
        .map(|l| l.to_string())
        .unwrap_or_else(|| "ffmpeg exited with an error".into())
}

/// Resolves when the cancel flag becomes true (never if the sender is gone).
pub async fn cancelled(rx: &mut watch::Receiver<bool>) {
    loop {
        if *rx.borrow_and_update() {
            return;
        }
        if rx.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

const TAIL_LINES: usize = 40;

/// Run one ffmpeg invocation in `cwd`, calling `on` with progress ticks at most every 100 ms.
/// The args must include `-progress pipe:1`. Cancelling kills the process (ffmpeg runs no
/// children of its own, so this is the whole tree).
pub async fn run_ffmpeg(
    ffmpeg: &Path,
    args: &[OsString],
    cwd: &Path,
    cancel: &mut watch::Receiver<bool>,
    on: &mut (dyn FnMut(Tick) + Send),
) -> Result<(), RunError> {
    let mut child = command(ffmpeg)
        .args(args)
        .current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| RunError::msg(format!("Could not start ffmpeg: {e}")))?;
    let stdout = child.stdout.take().ok_or_else(|| RunError::msg("No ffmpeg stdout"))?;
    let stderr = child.stderr.take().ok_or_else(|| RunError::msg("No ffmpeg stderr"))?;
    let tail_task = tokio::spawn(async move {
        let mut tail = VecDeque::with_capacity(TAIL_LINES);
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(l)) = lines.next_line().await {
            if tail.len() == TAIL_LINES {
                tail.pop_front();
            }
            tail.push_back(l);
        }
        Vec::from(tail)
    });

    let mut lines = BufReader::new(stdout).lines();
    let mut parser = ProgressParser::default();
    let mut last_emit: Option<Instant> = None;
    let status = loop {
        tokio::select! {
            line = lines.next_line() => match line {
                Ok(Some(l)) => {
                    if let Some(t) = parser.feed(&l) {
                        if t.end || last_emit.is_none_or(|i| i.elapsed() >= Duration::from_millis(100)) {
                            last_emit = Some(Instant::now());
                            on(t);
                        }
                    }
                }
                _ => {
                    // stdout closed: wait for exit, still honouring cancel.
                    tokio::select! {
                        s = child.wait() => break s,
                        _ = cancelled(cancel) => {
                            let _ = child.kill().await;
                            return Err(RunError::Cancelled);
                        }
                    }
                }
            },
            _ = cancelled(cancel) => {
                let _ = child.kill().await;
                return Err(RunError::Cancelled);
            }
        }
    };
    let status = status.map_err(|e| RunError::msg(format!("ffmpeg did not finish: {e}")))?;
    let tail = tail_task.await.unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        Err(RunError::Failed { message: error_headline(&tail), log: tail.join("\n") })
    }
}

/// Run a short ffmpeg command to completion (thumbnails, test encodes) with a timeout.
pub async fn run_quiet(ffmpeg: &Path, args: &[OsString], timeout: Duration) -> Result<(), String> {
    let fut = command(ffmpeg).args(args).stdout(Stdio::null()).stderr(Stdio::piped()).output();
    let out = tokio::time::timeout(timeout, fut)
        .await
        .map_err(|_| "timed out".to_string())?
        .map_err(|e| format!("Could not run ffmpeg: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let tail: Vec<String> = String::from_utf8_lossy(&out.stderr).lines().map(str::to_string).collect();
        Err(error_headline(&tail))
    }
}

/// Builds an argument vector from a mix of string literals and OS strings.
#[macro_export]
macro_rules! osargs {
    ($($a:expr),* $(,)?) => {{
        let v: Vec<std::ffi::OsString> = vec![$(std::ffi::OsString::from($a)),*];
        v
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "frame=18\nfps=0.00\nbitrate=1585.8kbits/s\ntotal_size=262192\nout_time_us=1322667\nout_time_ms=1322667\nout_time=00:00:01.322667\nspeed=2.61x\nprogress=continue\nframe=136\ntotal_size=3932208\nout_time_us=N/A\nout_time_ms=N/A\nspeed=N/A\nprogress=continue\nframe=150\ntotal_size=4474767\nout_time_us=5000000\nout_time_ms=5000000\nspeed=2.87x\nprogress=end\n";

    fn ticks(text: &str) -> Vec<Tick> {
        let mut p = ProgressParser::default();
        text.lines().filter_map(|l| p.feed(l)).collect()
    }

    #[test]
    fn parses_recorded_progress() {
        let t = ticks(SAMPLE);
        assert_eq!(t.len(), 3);
        assert!((t[0].out_time - 1.322667).abs() < 1e-9);
        assert_eq!(t[0].speed, Some(2.61));
        assert_eq!(t[0].size, Some(262192));
        // N/A keeps the previous values.
        assert!((t[1].out_time - 1.322667).abs() < 1e-9);
        assert_eq!(t[1].size, Some(3932208));
        assert!(t[2].end && (t[2].out_time - 5.0).abs() < 1e-9);
    }

    #[test]
    fn legacy_out_time_ms_only() {
        let t = ticks("out_time_ms=2500000\nspeed= 1.5x\nprogress=continue\n");
        assert!((t[0].out_time - 2.5).abs() < 1e-9);
        assert_eq!(t[0].speed, Some(1.5));
    }

    #[test]
    fn headline_prefers_real_error() {
        let tail: Vec<String> = ["[in#0] something", "x.mp4: No such file or directory", "Conversion failed!", ""]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(error_headline(&tail), "x.mp4: No such file or directory");
        assert_eq!(error_headline(&[]), "ffmpeg exited with an error");
    }
}
