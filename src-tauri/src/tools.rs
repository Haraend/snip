//! Locating `ffmpeg`/`ffprobe`, reading their version, encoders, and which hardware encoders work.
//! Order: custom path from settings -> app-managed copy -> PATH (+ common install dirs).

use serde::Serialize;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::proc::command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Custom,
    Managed,
    System,
}

/// Resolved tool locations plus what the ffmpeg build can do.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub source: Source,
    pub version: String,
    pub encoders: BTreeSet<String>,
    pub filters: BTreeSet<String>,
    pub xfade: BTreeSet<String>,
}

impl Tools {
    pub fn has(&self, encoder: &str) -> bool {
        self.encoders.contains(encoder)
    }
}

pub fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// The app-managed copy lives here (inside the app data dir).
pub fn managed_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("ffmpeg")
}

/// Directories searched besides `PATH`. GUI apps on macOS do not inherit the shell `PATH`,
/// so Homebrew/MacPorts locations are checked explicitly.
fn extra_dirs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "macos") {
        v.extend(["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"].map(PathBuf::from));
    } else if cfg!(target_os = "linux") {
        v.extend(["/usr/bin", "/usr/local/bin", "/snap/bin"].map(PathBuf::from));
    }
    v
}

fn pair_in(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let (a, b) = (dir.join(exe("ffmpeg")), dir.join(exe("ffprobe")));
    (a.is_file() && b.is_file()).then_some((a, b))
}

/// Resolve the ffmpeg/ffprobe pair. `custom` may point at the ffmpeg binary or its folder;
/// ffprobe is expected next to it.
pub fn locate(custom: Option<&Path>, managed: &Path, path_var: Option<&OsStr>) -> Option<(PathBuf, PathBuf, Source)> {
    if let Some(c) = custom {
        let dir = if c.is_dir() { c.to_path_buf() } else { c.parent()?.to_path_buf() };
        let ffprobe = dir.join(exe("ffprobe"));
        let ffmpeg = if c.is_file() { c.to_path_buf() } else { dir.join(exe("ffmpeg")) };
        return (ffmpeg.is_file() && ffprobe.is_file()).then_some((ffmpeg, ffprobe, Source::Custom));
    }
    if let Some((a, b)) = pair_in(managed) {
        return Some((a, b, Source::Managed));
    }
    let mut dirs: Vec<PathBuf> = path_var.map(|p| std::env::split_paths(p).collect()).unwrap_or_default();
    dirs.extend(extra_dirs());
    dirs.iter().find_map(|d| pair_in(d)).map(|(a, b)| (a, b, Source::System))
}

/// "ffmpeg version 7.1.1 Copyright ..." -> "7.1.1"; "ffmpeg version n6.0-12-g..." -> "6.0-12-g...".
pub fn parse_version(out: &str) -> Option<String> {
    let line = out.lines().next()?;
    let rest = line.strip_prefix("ffmpeg version ")?;
    let v = rest.split_whitespace().next()?;
    Some(v.trim_start_matches('n').to_string())
}

/// Names from `ffmpeg -hide_banner -filters` (flags, name, io, description).
pub fn parse_filters(out: &str) -> BTreeSet<String> {
    out.lines()
        .skip_while(|l| !l.trim_start().starts_with("---"))
        .skip(1)
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            (it.next()?.len() == 3).then_some(())?;
            it.next().map(str::to_string)
        })
        .collect()
}

/// Transition names from `ffmpeg -h filter=xfade` (the enum values: a name, then a number).
pub fn parse_xfade(out: &str) -> BTreeSet<String> {
    out.lines()
        .filter(|l| l.starts_with("     "))
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let name = it.next()?;
            it.next()?.parse::<i32>().ok()?;
            Some(name.to_string())
        })
        .collect()
}

/// Names from `ffmpeg -hide_banner -encoders` (the lines after the `------` separator).
pub fn parse_encoders(out: &str) -> BTreeSet<String> {
    out.lines()
        .skip_while(|l| !l.trim_start().starts_with("---"))
        .skip(1)
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let flags = it.next()?;
            if flags.len() != 6 {
                return None;
            }
            it.next().map(str::to_string)
        })
        .collect()
}

async fn output_of(program: &Path, args: &[&str]) -> Result<String, String> {
    let fut = command(program).args(args).output();
    let out = tokio::time::timeout(Duration::from_secs(20), fut)
        .await
        .map_err(|_| format!("{} did not respond", program.display()))?
        .map_err(|e| format!("Could not run {}: {e}", program.display()))?;
    if !out.status.success() {
        return Err(format!("{} exited with an error", program.display()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Locate the tools and query them. Errors are human-readable.
pub async fn detect(custom: Option<&Path>, managed: &Path) -> Result<Tools, String> {
    let path_var = std::env::var_os("PATH");
    let (ffmpeg, ffprobe, source) = locate(custom, managed, path_var.as_deref()).ok_or_else(|| match custom {
        Some(p) => format!("No ffmpeg and ffprobe found at {}", p.display()),
        None => "ffmpeg was not found on this computer".to_string(),
    })?;
    let version = parse_version(&output_of(&ffmpeg, &["-hide_banner", "-version"]).await?).unwrap_or_else(|| "unknown".into());
    // ffprobe must run too, or nothing works.
    output_of(&ffprobe, &["-hide_banner", "-version"]).await?;
    let encoders = parse_encoders(&output_of(&ffmpeg, &["-hide_banner", "-encoders"]).await?);
    // Optional: without them every filter is assumed to exist.
    let filters = output_of(&ffmpeg, &["-hide_banner", "-filters"]).await.map(|o| parse_filters(&o)).unwrap_or_default();
    let xfade = output_of(&ffmpeg, &["-hide_banner", "-h", "filter=xfade"]).await.map(|o| parse_xfade(&o)).unwrap_or_default();
    Ok(Tools { ffmpeg, ffprobe, source, version, encoders, filters, xfade })
}

/// Hardware encoders listed by this build whose tiny test encode succeeds. Listed is not enough:
/// builds include NVENC/AMF/QSV wrappers whether or not the GPU and driver exist.
pub async fn working_hw_encoders(tools: &Tools) -> Vec<String> {
    let mut set = tokio::task::JoinSet::new();
    for enc in crate::plan::hardware_candidates().into_iter().filter(|e| tools.has(e)) {
        let ffmpeg = tools.ffmpeg.clone();
        set.spawn(async move {
            let ok = crate::proc::run_quiet(&ffmpeg, &crate::plan::hw_test_args(enc), Duration::from_secs(15)).await.is_ok();
            (enc, ok)
        });
    }
    let mut ok = Vec::new();
    while let Some(Ok((enc, works))) = set.join_next().await {
        if works {
            ok.push(enc.to_string());
        }
    }
    ok.sort();
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_strings() {
        assert_eq!(parse_version("ffmpeg version 7.1.1 Copyright (c) 2000-2025").as_deref(), Some("7.1.1"));
        assert_eq!(parse_version("ffmpeg version n6.0-12-gabc Copyright").as_deref(), Some("6.0-12-gabc"));
        assert_eq!(parse_version("garbage"), None);
    }

    #[test]
    fn filters_and_xfade_lists() {
        let f = "Filters:\n  T.. = Timeline support\n ------\n T.C xfade             VV->V      Cross fade\n ... concat            N->N       Concat\n";
        assert_eq!(parse_filters(f).into_iter().collect::<Vec<_>>(), ["concat", "xfade"]);
        let x = "  transition   <int>  ..FV....... set cross fade transition (from -1 to 57) (default fade)\n     custom          -1           ..FV.......\n     fade            0            ..FV.......\n  duration <duration> ..FV\n";
        assert_eq!(parse_xfade(x).into_iter().collect::<Vec<_>>(), ["custom", "fade"]);
    }

    #[test]
    fn encoders_list() {
        let out = "Encoders:\n V..... = Video\n ------\n V....D libx264              libx264 H.264\n A....D aac                  AAC\n V..... libsvtav1            SVT-AV1\n";
        let e = parse_encoders(out);
        assert!(e.contains("libx264") && e.contains("aac") && e.contains("libsvtav1"));
        assert_eq!(e.len(), 3);
    }

    #[test]
    fn resolution_order() {
        let root = crate::testutil::temp_dir("tools");
        let (custom, managed, system) = (root.join("custom"), root.join("managed"), root.join("sys"));
        for d in [&custom, &managed, &system] {
            std::fs::create_dir_all(d).unwrap();
        }
        let put = |d: &Path| {
            for n in ["ffmpeg", "ffprobe"] {
                std::fs::write(d.join(exe(n)), b"").unwrap();
            }
        };
        let path_var = std::env::join_paths([&system]).unwrap();
        // Nothing in our dirs: only the extra system dirs could match (not asserted, machine-dependent).
        put(&system);
        let (a, _, src) = locate(None, &managed, Some(&path_var)).unwrap();
        assert_eq!((a, src), (system.join(exe("ffmpeg")), Source::System));
        put(&managed);
        assert_eq!(locate(None, &managed, Some(&path_var)).unwrap().2, Source::Managed);
        // Custom wins, as a folder or as the binary; a custom path without ffprobe is an error.
        assert!(locate(Some(&custom), &managed, Some(&path_var)).is_none());
        put(&custom);
        assert_eq!(locate(Some(&custom), &managed, None).unwrap().2, Source::Custom);
        let (a, b, _) = locate(Some(&custom.join(exe("ffmpeg"))), &managed, None).unwrap();
        assert_eq!((a, b), (custom.join(exe("ffmpeg")), custom.join(exe("ffprobe"))));
        let _ = std::fs::remove_dir_all(&root);
    }
}
