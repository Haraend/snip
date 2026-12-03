//! Folder listing and the on-disk cache of clip metadata, thumbnails and filmstrips.
//! Cache entries are keyed by path + modification time + size, so a changed file gets fresh
//! entries and reopening a folder reads everything straight from disk.

use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::osargs;
use crate::probe::Probe;

/// Extensions listed as clips (lowercase).
pub const VIDEO_EXTS: &[&str] = &["mp4", "mkv", "mov", "webm", "avi", "m4v", "ts", "mts", "m2ts", "flv", "wmv", "mpg", "mpeg", "3gp", "ogv"];

pub fn is_video(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| VIDEO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileStamp {
    pub path: PathBuf,
    pub size: u64,
    /// Milliseconds since the Unix epoch.
    pub modified: u64,
}

pub fn stamp(path: &Path) -> std::io::Result<FileStamp> {
    let m = std::fs::metadata(path)?;
    Ok(FileStamp { path: path.to_path_buf(), size: m.len(), modified: millis(m.modified().ok()) })
}

fn millis(t: Option<SystemTime>) -> u64 {
    t.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Video files directly inside `dir` (not recursive), newest first.
pub fn list_videos(dir: &Path) -> std::io::Result<Vec<FileStamp>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        if !is_video(&path) {
            continue;
        }
        // Follows symlinks; skips anything that is not a regular file.
        let Ok(m) = std::fs::metadata(&path) else { continue };
        if !m.is_file() {
            continue;
        }
        let hidden = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'));
        if hidden {
            continue;
        }
        out.push(FileStamp { path, size: m.len(), modified: millis(m.modified().ok()) });
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path)));
    Ok(out)
}

/// FNV-1a 64-bit: stable across Rust versions and platforms (unlike `DefaultHasher`).
pub fn fnv(bytes: impl IntoIterator<Item = u8>) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Cache key for a file version.
pub fn cache_key(s: &FileStamp) -> String {
    let path = s.path.as_os_str().as_encoded_bytes().iter().copied();
    let rest = format!("|{}|{}", s.size, s.modified).into_bytes();
    format!("{:016x}", fnv(path.chain(rest)))
}

/// Facts cached per clip for the list.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClipMeta {
    pub duration: f64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub video_codec: Option<String>,
    /// File name of the thumbnail inside the thumbs dir, when one could be made.
    pub thumb: Option<String>,
    pub error: Option<String>,
}

impl ClipMeta {
    pub fn from_probe(p: &Probe) -> Self {
        let size = p.video.as_ref().map(|v| v.display_size());
        ClipMeta {
            duration: p.duration,
            width: size.map(|s| s.0),
            height: size.map(|s| s.1),
            video_codec: p.video.as_ref().map(|v| v.codec.clone()),
            thumb: None,
            error: None,
        }
    }
}

/// Layout of the cache directory.
#[derive(Debug, Clone)]
pub struct Cache {
    pub root: PathBuf,
}

impl Cache {
    pub fn meta_dir(&self) -> PathBuf {
        self.root.join("meta")
    }
    pub fn thumbs_dir(&self) -> PathBuf {
        self.root.join("thumbs")
    }
    pub fn strips_dir(&self) -> PathBuf {
        self.root.join("strips")
    }
    pub fn proxies_dir(&self) -> PathBuf {
        self.root.join("proxies")
    }
    pub fn work_dir(&self) -> PathBuf {
        self.root.join("work")
    }

    pub fn read_meta(&self, key: &str) -> Option<ClipMeta> {
        let text = std::fs::read_to_string(self.meta_dir().join(format!("{key}.json"))).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn write_meta(&self, key: &str, meta: &ClipMeta) -> std::io::Result<()> {
        let dir = self.meta_dir();
        std::fs::create_dir_all(&dir)?;
        let json = serde_json::to_vec(meta).map_err(std::io::Error::other)?;
        let tmp = dir.join(format!("{key}.json.tmp"));
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, dir.join(format!("{key}.json")))
    }

    pub fn thumb_path(&self, key: &str) -> PathBuf {
        self.thumbs_dir().join(format!("{key}.jpg"))
    }

    pub fn strip_frame(&self, key: &str, count: usize, i: usize) -> PathBuf {
        self.strips_dir().join(format!("{key}-{count}")).join(format!("{i:03}.jpg"))
    }

    /// Remove cache files older than `max_age` (meta, thumbs, strips) — keeps the cache from
    /// growing forever with entries for files that changed or were deleted.
    pub fn prune(&self, max_age: Duration) {
        let now = SystemTime::now();
        let old = |p: &Path| {
            std::fs::metadata(p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| now.duration_since(t).ok())
                .is_some_and(|age| age > max_age)
        };
        for dir in [self.meta_dir(), self.thumbs_dir(), self.strips_dir()] {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if old(&p) {
                    let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
                }
            }
        }
    }
}

/// Keep at most `max_bytes` of files in `dir`, deleting the least recently modified first.
pub fn trim_dir(dir: &Path, max_bytes: u64, keep: Option<&Path>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file().then(|| (m.modified().unwrap_or(UNIX_EPOCH), m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort_by_key(|f| f.0);
    for (_, len, path) in files {
        if total <= max_bytes {
            break;
        }
        if Some(path.as_path()) == keep {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= len;
        }
    }
}

/// Where in the clip the list thumbnail is taken.
pub fn thumb_time(duration: f64) -> f64 {
    if duration <= 0.0 {
        0.0
    } else {
        (duration * 0.1).min(5.0).min(duration / 2.0)
    }
}

/// ffmpeg args for one small JPEG at `t` seconds. `fast` decodes keyframes only (quick even on
/// long recordings, but finds nothing when keyframes are sparse); otherwise it decodes from the
/// previous keyframe to `t`. `width`x`height` is filled and centre-cropped.
pub fn frame_args(input: &Path, t: f64, width: u32, height: u32, output: &Path, fast: bool) -> Vec<OsString> {
    let mut a = osargs!["-hide_banner", "-nostdin", "-y", "-v", "error"];
    if fast {
        a.extend(osargs!["-skip_frame", "nokey", "-noaccurate_seek"]);
    }
    if t > 0.0 {
        a.extend(osargs!["-ss", format!("{t:.3}")]);
    }
    a.extend(osargs!["-i", input, "-map", "0:v:0", "-frames:v", "1", "-an", "-sn", "-dn"]);
    a.extend(osargs![
        "-vf",
        format!("scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height},format=yuvj420p"),
        "-q:v",
        "5",
        "-f",
        "image2",
        output
    ]);
    a
}

/// Evenly spaced filmstrip times (centre of each slot).
pub fn strip_times(duration: f64, count: usize) -> Vec<f64> {
    (0..count).map(|i| duration * (i as f64 + 0.5) / count as f64).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_change_with_any_part() {
        let a = FileStamp { path: "/v/a.mp4".into(), size: 10, modified: 1000 };
        let k = cache_key(&a);
        assert_eq!(k.len(), 16);
        assert_eq!(k, cache_key(&a.clone()));
        assert_ne!(k, cache_key(&FileStamp { size: 11, ..a.clone() }));
        assert_ne!(k, cache_key(&FileStamp { modified: 1001, ..a.clone() }));
        assert_ne!(k, cache_key(&FileStamp { path: "/v/b.mp4".into(), ..a }));
        // Known FNV-1a vector.
        assert_eq!(fnv(*b"a"), 0xaf63dc4c8601ec8c);
    }

    #[test]
    fn listing_filters_and_sorts_newest_first() {
        let dir = crate::testutil::temp_dir("list");
        let mk = |name: &str, age_s: u64| {
            let p = dir.join(name);
            std::fs::write(&p, b"x").unwrap();
            let t = SystemTime::now() - Duration::from_secs(age_s);
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(t).unwrap();
        };
        mk("old.mp4", 300);
        mk("new.MKV", 10);
        mk("mid clip ü.webm", 100);
        mk("notes.txt", 1);
        mk(".hidden.mp4", 1);
        std::fs::create_dir(dir.join("folder.mp4")).unwrap();
        let names: Vec<String> = list_videos(&dir).unwrap().iter().map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["new.MKV", "mid clip ü.webm", "old.mp4"]);
        assert!(list_videos(&dir.join("missing")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn meta_cache_round_trip_and_trim() {
        let dir = crate::testutil::temp_dir("cache");
        let cache = Cache { root: dir.clone() };
        let meta = ClipMeta { duration: 12.5, width: Some(1920), height: Some(1080), video_codec: Some("h264".into()), thumb: Some("k.jpg".into()), error: None };
        assert!(cache.read_meta("k").is_none());
        cache.write_meta("k", &meta).unwrap();
        assert_eq!(cache.read_meta("k"), Some(meta));
        // trim_dir removes oldest first and spares `keep`.
        let p = dir.join("p");
        std::fs::create_dir_all(&p).unwrap();
        for (i, name) in ["a", "b", "c"].iter().enumerate() {
            let f = p.join(name);
            std::fs::write(&f, vec![0u8; 100]).unwrap();
            std::fs::File::options().write(true).open(&f).unwrap().set_modified(SystemTime::now() - Duration::from_secs(100 - i as u64 * 10)).unwrap();
        }
        trim_dir(&p, 150, Some(&p.join("a")));
        let mut left: Vec<_> = std::fs::read_dir(&p).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["a"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn frame_args_and_times() {
        let a: Vec<String> = frame_args(Path::new("/v/my clip.mkv"), 2.5, 128, 72, Path::new("/c/t.jpg"), true).iter().map(|s| s.to_string_lossy().into_owned()).collect();
        assert_eq!(
            a.join(" "),
            "-hide_banner -nostdin -y -v error -skip_frame nokey -noaccurate_seek -ss 2.500 -i /v/my clip.mkv -map 0:v:0 -frames:v 1 -an -sn -dn -vf scale=128:72:force_original_aspect_ratio=increase,crop=128:72,format=yuvj420p -q:v 5 -f image2 /c/t.jpg"
        );
        assert_eq!(strip_times(10.0, 4), vec![1.25, 3.75, 6.25, 8.75]);
        assert_eq!(thumb_time(0.0), 0.0);
        assert_eq!(thumb_time(4.0), 0.4);
        assert_eq!(thumb_time(600.0), 5.0);
    }
}
