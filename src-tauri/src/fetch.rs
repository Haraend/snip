//! Downloading a static ffmpeg + ffprobe into the app data dir (same approach as grab's yt-dlp
//! install: stream to a temp file, verify, move into place). Archive extraction is pure Rust and
//! platform-independent, so every platform row can be exercised from any OS.

use serde::Serialize;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Archive {
    Zip,
    TarXz,
}

/// One downloadable archive and the binaries (base names) taken from it.
#[derive(Debug)]
pub struct Asset {
    pub url: &'static str,
    pub archive: Archive,
    pub binaries: &'static [&'static str],
}

#[derive(Debug)]
pub struct Row {
    pub os: &'static str,
    pub arch: &'static str,
    pub exe_suffix: &'static str,
    pub source: &'static str,
    pub assets: &'static [Asset],
}

const BOTH: &[&str] = &["ffmpeg", "ffprobe"];

/// Per-platform "latest release" builds. All URLs are stable redirects to the newest release.
/// Windows on ARM runs the x64 build under emulation.
pub const ROWS: &[Row] = &[
    Row {
        os: "windows",
        arch: "x86_64",
        exe_suffix: ".exe",
        source: "gyan.dev",
        assets: &[Asset { url: "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip", archive: Archive::Zip, binaries: BOTH }],
    },
    Row {
        os: "windows",
        arch: "aarch64",
        exe_suffix: ".exe",
        source: "gyan.dev",
        assets: &[Asset { url: "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip", archive: Archive::Zip, binaries: BOTH }],
    },
    Row {
        os: "macos",
        arch: "aarch64",
        exe_suffix: "",
        source: "martin-riedl.de",
        assets: &[
            Asset { url: "https://ffmpeg.martin-riedl.de/redirect/latest/macos/arm64/release/ffmpeg.zip", archive: Archive::Zip, binaries: &["ffmpeg"] },
            Asset { url: "https://ffmpeg.martin-riedl.de/redirect/latest/macos/arm64/release/ffprobe.zip", archive: Archive::Zip, binaries: &["ffprobe"] },
        ],
    },
    Row {
        os: "macos",
        arch: "x86_64",
        exe_suffix: "",
        source: "martin-riedl.de",
        assets: &[
            Asset { url: "https://ffmpeg.martin-riedl.de/redirect/latest/macos/amd64/release/ffmpeg.zip", archive: Archive::Zip, binaries: &["ffmpeg"] },
            Asset { url: "https://ffmpeg.martin-riedl.de/redirect/latest/macos/amd64/release/ffprobe.zip", archive: Archive::Zip, binaries: &["ffprobe"] },
        ],
    },
    Row {
        os: "linux",
        arch: "x86_64",
        exe_suffix: "",
        source: "johnvansickle.com",
        assets: &[Asset { url: "https://johnvansickle.com/ffmpeg/releases/ffmpeg-release-amd64-static.tar.xz", archive: Archive::TarXz, binaries: BOTH }],
    },
    Row {
        os: "linux",
        arch: "aarch64",
        exe_suffix: "",
        source: "johnvansickle.com",
        assets: &[Asset { url: "https://johnvansickle.com/ffmpeg/releases/ffmpeg-release-arm64-static.tar.xz", archive: Archive::TarXz, binaries: BOTH }],
    },
];

pub fn row_for(os: &str, arch: &str) -> Option<&'static Row> {
    ROWS.iter().find(|r| r.os == os && r.arch == arch)
}

pub fn current_row() -> Option<&'static Row> {
    row_for(std::env::consts::OS, std::env::consts::ARCH)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FetchProgress {
    /// "download" or "extract".
    pub phase: &'static str,
    /// 1-based archive number and how many there are.
    pub part: usize,
    pub parts: usize,
    pub done: u64,
    pub total: Option<u64>,
}

const CANCELLED: &str = "Cancelled";

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .build()
        .into()
}

/// Stream `url` into `dest`. Blocking; run on a blocking thread.
fn download(url: &str, dest: &Path, cancel: &AtomicBool, on: &mut dyn FnMut(u64, Option<u64>)) -> Result<(), String> {
    let mut resp = agent().get(url).call().map_err(|e| format!("Download failed: {e}"))?;
    let total = resp.body().content_length();
    let mut reader = resp.body_mut().as_reader();
    let mut file = std::fs::File::create(dest).map_err(|e| format!("Cannot write {}: {e}", dest.display()))?;
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    let mut last = Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        let n = reader.read(&mut buf).map_err(|e| format!("Download interrupted: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| format!("Write failed: {e}"))?;
        done += n as u64;
        if last.elapsed() >= Duration::from_millis(100) {
            on(done, total);
            last = Instant::now();
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    on(done, total);
    if total.is_some_and(|t| t != done) {
        return Err("Download ended early".into());
    }
    Ok(())
}

/// Base name of an archive entry path, accepting both separators (zip files built on Windows).
fn entry_base(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

fn copy_out(mut r: impl Read, dest: &Path, cancel: &AtomicBool) -> Result<(), String> {
    let mut f = std::fs::File::create(dest).map_err(|e| format!("Cannot write {}: {e}", dest.display()))?;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        let n = r.read(&mut buf).map_err(|e| format!("Extract failed: {e}"))?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n]).map_err(|e| format!("Write failed: {e}"))?;
    }
    f.flush().map_err(|e| e.to_string())
}

/// Extract the files whose base name is in `wanted` (anywhere in the archive) into `out_dir`.
/// Returns the paths written. Archive layouts change between releases, so only names matter.
pub fn extract(archive: &Path, kind: Archive, wanted: &[String], out_dir: &Path, cancel: &AtomicBool) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let file = std::fs::File::open(archive).map_err(|e| format!("Cannot open download: {e}"))?;
    let mut written = Vec::new();
    match kind {
        Archive::Zip => {
            let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| format!("Not a valid zip: {e}"))?;
            for i in 0..zip.len() {
                let entry = zip.by_index(i).map_err(|e| format!("Broken zip: {e}"))?;
                if !entry.is_file() {
                    continue;
                }
                let name = entry.name().map_err(|e| format!("Broken zip: {e}"))?.into_owned();
                let base = entry_base(&name);
                if let Some(w) = wanted.iter().find(|w| w.as_str() == base) {
                    let dest = out_dir.join(w);
                    copy_out(entry, &dest, cancel)?;
                    written.push(dest);
                }
            }
        }
        Archive::TarXz => {
            let xz = lzma_rust2::XzReader::new(std::io::BufReader::new(file), true);
            let mut tar = tar::Archive::new(xz);
            for entry in tar.entries().map_err(|e| format!("Broken archive: {e}"))? {
                let entry = entry.map_err(|e| format!("Broken archive: {e}"))?;
                if !entry.header().entry_type().is_file() {
                    continue;
                }
                let name = entry.path().map_err(|e| format!("Broken archive: {e}"))?.to_string_lossy().into_owned();
                let base = entry_base(&name).to_string();
                if let Some(w) = wanted.iter().find(|w| **w == base) {
                    let dest = out_dir.join(w);
                    copy_out(entry, &dest, cancel)?;
                    written.push(dest);
                }
            }
        }
    }
    Ok(written)
}

/// Download and unpack `row` into `dest_dir` (replacing what is there). Blocking.
pub fn install(row: &Row, dest_dir: &Path, cancel: &AtomicBool, on: &mut dyn FnMut(FetchProgress)) -> Result<Vec<PathBuf>, String> {
    let parent = dest_dir.parent().ok_or("Invalid destination")?;
    std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
    let staging = parent.join("ffmpeg-download");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let result = (|| {
        let bin = staging.join("bin");
        let parts = row.assets.len();
        let mut found = Vec::new();
        for (i, asset) in row.assets.iter().enumerate() {
            let ext = match asset.archive {
                Archive::Zip => "zip",
                Archive::TarXz => "tar.xz",
            };
            let file = staging.join(format!("part{i}.{ext}"));
            download(asset.url, &file, cancel, &mut |done, total| on(FetchProgress { phase: "download", part: i + 1, parts, done, total }))?;
            on(FetchProgress { phase: "extract", part: i + 1, parts, done: 0, total: None });
            let wanted: Vec<String> = asset.binaries.iter().map(|b| format!("{b}{}", row.exe_suffix)).collect();
            let got = extract(&file, asset.archive, &wanted, &bin, cancel)?;
            let _ = std::fs::remove_file(&file);
            for w in &wanted {
                if !got.iter().any(|g| g.file_name().is_some_and(|n| n == w.as_str())) {
                    return Err(format!("{w} was not in the download"));
                }
            }
            found.extend(got);
        }
        #[cfg(unix)]
        for f in &found {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        }
        let _ = std::fs::remove_dir_all(dest_dir);
        std::fs::rename(&bin, dest_dir).map_err(|e| format!("Cannot move ffmpeg into place: {e}"))?;
        Ok(found.iter().filter_map(|f| f.file_name()).map(|n| dest_dir.join(n)).collect())
    })();
    let _ = std::fs::remove_dir_all(&staging);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_covers_desktop_platforms() {
        for (os, arch) in [("windows", "x86_64"), ("macos", "aarch64"), ("macos", "x86_64"), ("linux", "x86_64"), ("linux", "aarch64")] {
            let r = row_for(os, arch).unwrap_or_else(|| panic!("{os}/{arch}"));
            let mut bins: Vec<&str> = r.assets.iter().flat_map(|a| a.binaries.iter().copied()).collect();
            bins.sort();
            assert_eq!(bins, ["ffmpeg", "ffprobe"]);
            assert!(r.assets.iter().all(|a| a.url.starts_with("https://")));
        }
        assert!(current_row().is_some());
        assert_eq!(entry_base("ffmpeg-9.1-essentials_build/bin/ffmpeg.exe"), "ffmpeg.exe");
        assert_eq!(entry_base("a\\b\\ffprobe.exe"), "ffprobe.exe");
    }

    #[test]
    fn extracts_nested_entries_from_zip_and_tar_xz() {
        let dir = crate::testutil::temp_dir("extract");
        let no = AtomicBool::new(false);
        // Zip with a nested layout and a decoy.
        let zpath = dir.join("a.zip");
        {
            let mut w = zip::ZipWriter::new(std::fs::File::create(&zpath).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            for (name, body) in [("build/bin/ffmpeg.exe", "FF"), ("build/bin/ffprobe.exe", "FP"), ("build/doc/ffmpeg.exe.html", "x")] {
                w.start_file(name, o).unwrap();
                w.write_all(body.as_bytes()).unwrap();
            }
            w.finish().unwrap();
        }
        let out = dir.join("zip-out");
        let got = extract(&zpath, Archive::Zip, &["ffmpeg.exe".into(), "ffprobe.exe".into()], &out, &no).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(std::fs::read_to_string(out.join("ffprobe.exe")).unwrap(), "FP");

        // tar.xz
        let tpath = dir.join("a.tar.xz");
        {
            let xz = lzma_rust2::XzWriter::new(std::fs::File::create(&tpath).unwrap(), lzma_rust2::XzOptions::default()).unwrap();
            let mut b = tar::Builder::new(xz);
            for (name, body) in [("ffmpeg-9.1-amd64-static/ffmpeg", "BIN"), ("ffmpeg-9.1-amd64-static/manpages/ffmpeg.txt", "x")] {
                let mut h = tar::Header::new_gnu();
                h.set_size(body.len() as u64);
                h.set_mode(0o755);
                h.set_cksum();
                b.append_data(&mut h, name, body.as_bytes()).unwrap();
            }
            b.into_inner().unwrap().finish().unwrap();
        }
        let out = dir.join("tar-out");
        let got = extract(&tpath, Archive::TarXz, &["ffmpeg".into()], &out, &no).unwrap();
        assert_eq!(got, vec![out.join("ffmpeg")]);
        assert_eq!(std::fs::read_to_string(out.join("ffmpeg")).unwrap(), "BIN");
        // Cancel stops extraction.
        let yes = AtomicBool::new(true);
        assert_eq!(extract(&tpath, Archive::TarXz, &["ffmpeg".into()], &dir.join("c"), &yes).unwrap_err(), CANCELLED);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Downloads every platform row for real and checks the binaries come out. Network; slow.
    /// `cargo test -- --ignored download_every_platform --nocapture`
    #[test]
    #[ignore]
    fn download_every_platform() {
        let root = crate::testutil::temp_dir("fetch-all");
        let no = AtomicBool::new(false);
        let mut seen = std::collections::HashSet::new();
        let mut failures = Vec::new();
        for row in ROWS {
            if !seen.insert(row.assets[0].url) {
                continue;
            }
            let dest = root.join(format!("{}-{}", row.os, row.arch)).join("ffmpeg");
            let started = Instant::now();
            match install(row, &dest, &no, &mut |_| {}) {
                Ok(files) => {
                    let sizes: Vec<(String, u64)> =
                        files.iter().map(|f| (f.file_name().unwrap().to_string_lossy().into_owned(), std::fs::metadata(f).map(|m| m.len()).unwrap_or(0))).collect();
                    eprintln!("{}/{} ({}): {:?} in {:.0?}", row.os, row.arch, row.source, sizes, started.elapsed());
                    for b in ["ffmpeg", "ffprobe"] {
                        let name = format!("{b}{}", row.exe_suffix);
                        match sizes.iter().find(|(n, _)| *n == name) {
                            Some((_, len)) if *len > 5_000_000 => {}
                            other => failures.push(format!("{}/{}: {name} {other:?}", row.os, row.arch)),
                        }
                    }
                }
                Err(e) => failures.push(format!("{}/{}: {e}", row.os, row.arch)),
            }
            let _ = std::fs::remove_dir_all(dest.parent().unwrap());
        }
        let _ = std::fs::remove_dir_all(&root);
        assert!(failures.is_empty(), "{failures:#?}");
    }
}
