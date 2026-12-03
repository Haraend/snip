//! Folder listing and the on-disk cache of clip metadata, thumbnails and filmstrips.
//! Cache entries are keyed by path + modification time + size, so a changed file gets fresh
//! entries and reopening a folder reads everything straight from disk.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::VecDeque;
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
    /// Creation time where the OS provides it, else the modified time.
    pub created: u64,
}

pub fn stamp(path: &Path) -> std::io::Result<FileStamp> {
    let m = std::fs::metadata(path)?;
    Ok(stamp_of(path.to_path_buf(), &m))
}

fn stamp_of(path: PathBuf, m: &std::fs::Metadata) -> FileStamp {
    let modified = millis(m.modified().ok());
    FileStamp { path, size: m.len(), modified, created: m.created().ok().map(|t| millis(Some(t))).unwrap_or(modified) }
}

fn millis(t: Option<SystemTime>) -> u64 {
    t.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SortKey {
    #[default]
    Modified,
    Created,
    Name,
    Size,
    Length,
}

/// How clips (and, by name or date, folders) are ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Sort {
    pub key: SortKey,
    pub desc: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Sort { key: SortKey::Modified, desc: true }
    }
}

/// Case-insensitive comparison where digit runs compare as numbers ("Clip 2" < "Clip 10").
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    fn digits(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
        let mut s = String::new();
        while let Some(c) = it.next_if(char::is_ascii_digit) {
            s.push(c);
        }
        s
    }
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let (n, m) = (digits(&mut x), digits(&mut y));
                let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let o = n.len().cmp(&m.len()).then_with(|| n.cmp(m));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                x.next();
                y.next();
                let o = c.to_lowercase().cmp(d.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
            }
        }
    }
}

fn file_name(p: &Path) -> &str {
    p.file_name().and_then(|n| n.to_str()).unwrap_or_default()
}

fn directed(o: Ordering, desc: bool) -> Ordering {
    if desc {
        o.reverse()
    } else {
        o
    }
}

/// Order two clips. Unknown lengths always sort last.
fn cmp_clips(a: &FileStamp, b: &FileStamp, sort: Sort, length: &dyn Fn(&FileStamp) -> Option<f64>) -> Ordering {
    let by_name = || natural_cmp(file_name(&a.path), file_name(&b.path)).then_with(|| a.path.cmp(&b.path));
    let primary = match sort.key {
        SortKey::Modified => a.modified.cmp(&b.modified),
        SortKey::Created => a.created.cmp(&b.created),
        SortKey::Size => a.size.cmp(&b.size),
        SortKey::Name => Ordering::Equal,
        SortKey::Length => match (length(a), length(b)) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            (Some(_), None) => return Ordering::Less,
            (None, Some(_)) => return Ordering::Greater,
            (None, None) => Ordering::Equal,
        },
    };
    let primary = directed(primary, sort.desc);
    if primary != Ordering::Equal {
        return primary;
    }
    // Ties fall back to name, in the chosen direction for a name sort and ascending otherwise.
    let n = by_name();
    if sort.key == SortKey::Name {
        directed(n, sort.desc)
    } else {
        n
    }
}

/// A subfolder row.
#[derive(Debug, Clone, PartialEq)]
pub struct FolderStamp {
    pub path: PathBuf,
    pub modified: u64,
    pub created: u64,
    /// Video files directly inside; `None` when the folder cannot be read.
    pub clips: Option<u32>,
}

/// Folders follow the date for the date sorts and the name otherwise.
fn cmp_folders(a: &FolderStamp, b: &FolderStamp, sort: Sort) -> Ordering {
    let name = natural_cmp(file_name(&a.path), file_name(&b.path)).then_with(|| a.path.cmp(&b.path));
    match sort.key {
        SortKey::Modified => directed(a.modified.cmp(&b.modified), sort.desc).then(name),
        SortKey::Created => directed(a.created.cmp(&b.created), sort.desc).then(name),
        _ => directed(name, sort.desc),
    }
}

/// Entries per folder that are looked at when counting its clips or searching.
const COUNT_CAP: usize = 20_000;

#[derive(Debug, Clone, Copy)]
pub struct SearchLimits {
    pub max_depth: usize,
    pub max_entries: usize,
    pub max_hits: usize,
}

pub const SEARCH_LIMITS: SearchLimits = SearchLimits { max_depth: 8, max_entries: 100_000, max_hits: 500 };

#[cfg(windows)]
fn os_hidden(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    // hidden | system
    m.file_attributes() & 0x6 != 0
}

#[cfg(not(windows))]
fn os_hidden(_: &std::fs::Metadata) -> bool {
    false
}

/// Junctions and other reparse points are never entered.
#[cfg(windows)]
fn is_reparse(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn is_reparse(_: &std::fs::Metadata) -> bool {
    false
}

fn dot_hidden(name: &str) -> bool {
    name.starts_with('.')
}

enum Item {
    Folder(FolderStamp),
    Clip(FileStamp),
}

/// Classify one directory entry: a real, visible subfolder, a video file, or nothing.
/// Directory symlinks and junctions are skipped so no loop can form.
fn classify(entry: &std::fs::DirEntry, count: bool) -> Option<Item> {
    let path = entry.path();
    let name = entry.file_name();
    let name = name.to_string_lossy();
    if dot_hidden(&name) {
        return None;
    }
    let ft = entry.file_type().ok()?;
    if ft.is_dir() {
        let m = entry.metadata().ok()?;
        if os_hidden(&m) || is_reparse(&m) {
            return None;
        }
        let modified = millis(m.modified().ok());
        let created = m.created().ok().map(|t| millis(Some(t))).unwrap_or(modified);
        let clips = if count { count_clips(&path) } else { None };
        return Some(Item::Folder(FolderStamp { path, modified, created, clips }));
    }
    if !is_video(&path) {
        return None;
    }
    // Follows file symlinks; skips anything that is not a regular file.
    let m = std::fs::metadata(&path).ok()?;
    (m.is_file() && !os_hidden(&m)).then(|| Item::Clip(stamp_of(path, &m)))
}

fn count_clips(dir: &Path) -> Option<u32> {
    let rd = std::fs::read_dir(dir).ok()?;
    let mut n = 0;
    for e in rd.take(COUNT_CAP).flatten() {
        let name = e.file_name();
        let Some(name) = name.to_str() else { continue };
        if !dot_hidden(name) && is_video(Path::new(name)) && e.file_type().is_ok_and(|t| !t.is_dir()) {
            n += 1;
        }
    }
    Some(n)
}

#[derive(Debug, Default)]
pub struct DirListing {
    pub folders: Vec<FolderStamp>,
    pub clips: Vec<FileStamp>,
}

/// Subfolders and video files directly inside `dir`, each sorted by `sort`. `length` supplies
/// known clip durations for the length sort.
pub fn list_dir(dir: &Path, sort: Sort, length: &dyn Fn(&FileStamp) -> Option<f64>) -> std::io::Result<DirListing> {
    let mut out = DirListing::default();
    for entry in std::fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        match classify(&entry, true) {
            Some(Item::Folder(f)) => out.folders.push(f),
            Some(Item::Clip(c)) => out.clips.push(c),
            None => {}
        }
    }
    out.folders.sort_by(|a, b| cmp_folders(a, b, sort));
    out.clips.sort_by(|a, b| cmp_clips(a, b, sort, length));
    Ok(out)
}

/// Clips under `root` (any depth, within `limits`) whose file name contains `query`, sorted by
/// `sort`. Each hit carries its folder relative to `root` (empty at the top level).
pub fn search(root: &Path, query: &str, sort: Sort, length: &dyn Fn(&FileStamp) -> Option<f64>, limits: SearchLimits) -> Vec<(FileStamp, PathBuf)> {
    let q = query.trim().to_lowercase();
    let mut hits: Vec<(FileStamp, PathBuf)> = Vec::new();
    if q.is_empty() {
        return hits;
    }
    let mut seen = 0usize;
    let mut queue = VecDeque::from([(root.to_path_buf(), PathBuf::new(), 0usize)]);
    'walk: while let Some((dir, rel, depth)) = queue.pop_front() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            seen += 1;
            if seen > limits.max_entries {
                break 'walk;
            }
            match classify(&entry, false) {
                Some(Item::Folder(f)) if depth < limits.max_depth => queue.push_back((f.path, rel.join(entry.file_name()), depth + 1)),
                Some(Item::Clip(c)) if file_name(&c.path).to_lowercase().contains(&q) => {
                    hits.push((c, rel.clone()));
                    if hits.len() >= limits.max_hits {
                        break 'walk;
                    }
                }
                _ => {}
            }
        }
    }
    hits.sort_by(|a, b| cmp_clips(&a.0, &b.0, sort, length));
    hits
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
        let a = FileStamp { path: "/v/a.mp4".into(), size: 10, modified: 1000, created: 1000 };
        let k = cache_key(&a);
        assert_eq!(k.len(), 16);
        assert_eq!(k, cache_key(&a.clone()));
        assert_ne!(k, cache_key(&FileStamp { size: 11, ..a.clone() }));
        assert_ne!(k, cache_key(&FileStamp { modified: 1001, ..a.clone() }));
        assert_ne!(k, cache_key(&FileStamp { path: "/v/b.mp4".into(), ..a }));
        // Known FNV-1a vector.
        assert_eq!(fnv(*b"a"), 0xaf63dc4c8601ec8c);
    }

    fn mk(dir: &Path, name: &str, age_s: u64, size: usize) {
        let p = dir.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, vec![b'x'; size]).unwrap();
        let t = SystemTime::now() - Duration::from_secs(age_s);
        std::fs::File::options().write(true).open(&p).unwrap().set_modified(t).unwrap();
    }

    fn names(v: &[FileStamp]) -> Vec<String> {
        v.iter().map(|f| file_name(&f.path).to_string()).collect()
    }

    const NO_LEN: &dyn Fn(&FileStamp) -> Option<f64> = &|_| None;

    #[test]
    fn listing_has_folders_and_clips_newest_first() {
        let dir = crate::testutil::temp_dir("list");
        mk(&dir, "old.mp4", 300, 1);
        mk(&dir, "new.MKV", 10, 1);
        mk(&dir, "mid clip ü.webm", 100, 1);
        mk(&dir, "notes.txt", 1, 1);
        mk(&dir, ".hidden.mp4", 1, 1);
        mk(&dir, "Apex Legends Clips/a.mp4", 5, 1);
        mk(&dir, "Apex Legends Clips/b.mkv", 5, 1);
        mk(&dir, "Apex Legends Clips/c.txt", 5, 1);
        std::fs::create_dir(dir.join("Valorant")).unwrap();
        std::fs::create_dir(dir.join(".git")).unwrap();
        std::fs::create_dir(dir.join("folder.mp4")).unwrap();
        let l = list_dir(&dir, Sort::default(), NO_LEN).unwrap();
        assert_eq!(names(&l.clips), ["new.MKV", "mid clip ü.webm", "old.mp4"]);
        let folders: Vec<_> = l.folders.iter().map(|f| (file_name(&f.path).to_string(), f.clips)).collect();
        assert_eq!(folders.len(), 3);
        assert!(folders.contains(&("Apex Legends Clips".into(), Some(2))));
        assert!(folders.contains(&("Valorant".into(), Some(0))));
        assert!(folders.contains(&("folder.mp4".into(), Some(0))));
        assert!(list_dir(&dir.join("missing"), Sort::default(), NO_LEN).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn natural_order_ignores_case_and_compares_numbers() {
        let mut v = vec!["Clip 10", "clip 2", "Clip 1", "clip 02", "Clip 1a", "Zed", "apex", "Clip"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["apex", "Clip", "Clip 1", "Clip 1a", "clip 02", "clip 2", "Clip 10", "Zed"]);
        assert_eq!(natural_cmp("a9", "a10"), Ordering::Less);
        assert_eq!(natural_cmp("x", "x"), Ordering::Equal);
    }

    #[test]
    fn every_sort_key_and_direction() {
        let dir = crate::testutil::temp_dir("sort");
        mk(&dir, "Clip 10.mp4", 300, 30);
        mk(&dir, "clip 2.mp4", 100, 10);
        mk(&dir, "Clip 1.mp4", 200, 20);
        let lens = |s: &FileStamp| match file_name(&s.path) {
            "Clip 10.mp4" => Some(5.0),
            "clip 2.mp4" => Some(60.0),
            _ => None,
        };
        let get = |key, desc| names(&list_dir(&dir, Sort { key, desc }, &lens).unwrap().clips);
        assert_eq!(get(SortKey::Modified, true), ["clip 2.mp4", "Clip 1.mp4", "Clip 10.mp4"]);
        assert_eq!(get(SortKey::Modified, false), ["Clip 10.mp4", "Clip 1.mp4", "clip 2.mp4"]);
        assert_eq!(get(SortKey::Name, false), ["Clip 1.mp4", "clip 2.mp4", "Clip 10.mp4"]);
        assert_eq!(get(SortKey::Name, true), ["Clip 10.mp4", "clip 2.mp4", "Clip 1.mp4"]);
        assert_eq!(get(SortKey::Size, false), ["clip 2.mp4", "Clip 1.mp4", "Clip 10.mp4"]);
        assert_eq!(get(SortKey::Size, true), ["Clip 10.mp4", "Clip 1.mp4", "clip 2.mp4"]);
        // Unknown lengths stay last in both directions.
        assert_eq!(get(SortKey::Length, false), ["Clip 10.mp4", "clip 2.mp4", "Clip 1.mp4"]);
        assert_eq!(get(SortKey::Length, true), ["clip 2.mp4", "Clip 10.mp4", "Clip 1.mp4"]);
        // Created falls back to modified where the OS has no birth time, so only check it is a permutation.
        assert_eq!(get(SortKey::Created, true).len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folders_sort_by_name_or_date() {
        let dir = crate::testutil::temp_dir("fsort");
        for (n, age) in [("B 10", 300), ("b 2", 100), ("A", 200)] {
            std::fs::create_dir(dir.join(n)).unwrap();
            let t = SystemTime::now() - Duration::from_secs(age);
            std::fs::File::open(dir.join(n)).unwrap().set_modified(t).unwrap();
        }
        let get = |key, desc| {
            list_dir(&dir, Sort { key, desc }, NO_LEN).unwrap().folders.iter().map(|f| file_name(&f.path).to_string()).collect::<Vec<_>>()
        };
        assert_eq!(get(SortKey::Name, false), ["A", "b 2", "B 10"]);
        assert_eq!(get(SortKey::Size, true), ["B 10", "b 2", "A"]);
        assert_eq!(get(SortKey::Modified, true), ["b 2", "A", "B 10"]);
        assert_eq!(get(SortKey::Modified, false), ["B 10", "A", "b 2"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn directory_symlinks_are_not_followed() {
        let dir = crate::testutil::temp_dir("loop");
        mk(&dir, "sub/a.mp4", 1, 1);
        std::os::unix::fs::symlink(&dir, dir.join("sub/back")).unwrap();
        std::os::unix::fs::symlink(dir.join("sub/a.mp4"), dir.join("link.mp4")).unwrap();
        let l = list_dir(&dir.join("sub"), Sort::default(), NO_LEN).unwrap();
        assert!(l.folders.is_empty());
        assert_eq!(names(&l.clips), ["a.mp4"]);
        // A file symlink still lists as a clip.
        assert_eq!(names(&list_dir(&dir, Sort::default(), NO_LEN).unwrap().clips).len(), 1);
        let hits = search(&dir, "mp4", Sort::default(), NO_LEN, SEARCH_LIMITS);
        assert_eq!(hits.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_is_recursive_with_relative_folders_and_caps() {
        let dir = crate::testutil::temp_dir("search");
        mk(&dir, "Ace top.mp4", 1, 1);
        mk(&dir, "OBS/Apex Legends Clips/ace one.mp4", 2, 1);
        mk(&dir, "OBS/Valorant/Ranked/ACE two.mkv", 3, 1);
        mk(&dir, "OBS/Valorant/Ranked/other.mp4", 3, 1);
        mk(&dir, "OBS/.cache/ace hidden.mp4", 3, 1);
        let hits = search(&dir, " ace ", Sort::default(), NO_LEN, SEARCH_LIMITS);
        let got: Vec<_> = hits.iter().map(|(s, r)| (file_name(&s.path).to_string(), r.clone())).collect();
        assert_eq!(
            got,
            [
                ("Ace top.mp4".to_string(), PathBuf::new()),
                ("ace one.mp4".to_string(), PathBuf::from("OBS").join("Apex Legends Clips")),
                ("ACE two.mkv".to_string(), PathBuf::from("OBS").join("Valorant").join("Ranked")),
            ]
        );
        assert!(search(&dir, "", Sort::default(), NO_LEN, SEARCH_LIMITS).is_empty());
        let shallow = SearchLimits { max_depth: 2, ..SEARCH_LIMITS };
        assert_eq!(search(&dir, "ace", Sort::default(), NO_LEN, shallow).len(), 2);
        let few = SearchLimits { max_hits: 1, ..SEARCH_LIMITS };
        assert_eq!(search(&dir, "ace", Sort::default(), NO_LEN, few).len(), 1);
        let tiny = SearchLimits { max_entries: 2, ..SEARCH_LIMITS };
        assert!(search(&dir, "ace", Sort::default(), NO_LEN, tiny).len() < 3);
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
