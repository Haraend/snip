mod clip;
mod export;
mod files;
mod fetch;
mod grab;
mod library;
mod media;
mod plan;
mod preview;
mod probe;
mod proc;
mod queue;
mod settings;
mod tools;
mod update;
#[cfg(test)]
mod e2e;

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::{watch, Semaphore};

use library::{Cache, ClipMeta, FileStamp};
use plan::{Caps, ExportOptions};
use probe::Probe;
use proc::RunError;
use queue::FileFailure;
use settings::Settings;
use tools::Tools;

/// Error type returned to the frontend. Commands return `Result<T, AppError>`;
/// the frontend receives the message string in the rejected promise.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Message(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl From<String> for AppError {
    fn from(s: String) -> Self {
        AppError::Message(s)
    }
}

impl From<&str> for AppError {
    fn from(s: &str) -> Self {
        AppError::Message(s.to_string())
    }
}

type Res<T> = Result<T, AppError>;

struct AppState {
    settings: Mutex<Settings>,
    config_file: PathBuf,
    data_dir: PathBuf,
    videos_dir: Option<PathBuf>,
    cache: Cache,
    tools: Mutex<Option<Tools>>,
    caps: Mutex<Caps>,
    probes: Mutex<HashMap<PathBuf, (FileStamp, Probe)>>,
    pending_open: Mutex<Vec<String>>,
    /// When a file was last opened; background thumbnail work waits until playback has started.
    last_open: Mutex<Option<Instant>>,
    /// Bumped when the clip list changes folder; stale thumbnail work stops.
    list_gen: Arc<AtomicU64>,
    strip_gen: Arc<AtomicU64>,
    thumbs: Arc<Semaphore>,
    strips: Arc<Semaphore>,
    queue: Mutex<JobQueue>,
    install_cancel: Mutex<Option<Arc<AtomicBool>>>,
    media: tokio::sync::OnceCell<media::MediaServer>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn ffmpeg_tools(state: &AppState) -> Res<Tools> {
    lock(&state.tools).clone().ok_or_else(|| AppError::Message("ffmpeg is not available".into()))
}

/// The detected tools, detecting them now when `tools_status` has not finished yet, so opening a
/// file never waits for the full status check (GPU test encodes).
async fn tools_ready(state: &AppState) -> Res<Tools> {
    if let Some(t) = lock(&state.tools).clone() {
        return Ok(t);
    }
    let custom = lock(&state.settings).ffmpeg_path.clone();
    let t = tools::detect(custom.as_deref().map(Path::new), &tools::managed_dir(&state.data_dir)).await?;
    lock(&state.tools).get_or_insert(t.clone());
    Ok(t)
}

fn path_string(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

// ---------- app state and settings ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    version: &'static str,
    os: &'static str,
    settings: Settings,
    folders: Vec<String>,
    export_dir: String,
    videos_dir: Option<String>,
    size_presets: &'static [plan::SizePreset],
}

fn app_info_of(state: &AppState) -> AppInfo {
    let s = lock(&state.settings).clone();
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        os: std::env::consts::OS,
        folders: s.effective_folders(state.videos_dir.as_deref()),
        export_dir: path_string(&s.export_dir(state.videos_dir.as_deref(), &state.data_dir)),
        videos_dir: state.videos_dir.as_deref().map(path_string),
        size_presets: plan::SIZE_PRESETS,
        settings: s,
    }
}

#[tauri::command]
fn app_info(app: AppHandle, state: State<'_, AppState>) -> AppInfo {
    let info = app_info_of(&state);
    allow_dirs(&app, &info);
    info
}

/// Pinned folders and the export folder are readable through the asset protocol (thumbnails,
/// and video on Windows/macOS). Nothing else is.
fn allow_dirs(app: &AppHandle, info: &AppInfo) {
    let scope = app.asset_protocol_scope();
    for d in info.folders.iter().chain([&info.export_dir]) {
        let _ = scope.allow_directory(d, false);
    }
}

#[tauri::command]
fn save_settings(app: AppHandle, state: State<'_, AppState>, settings: Settings) -> Res<AppInfo> {
    let mut s = settings.normalized();
    {
        let cur = lock(&state.settings);
        s.clip_sort = cur.clip_sort;
        s.expanded = cur.expanded.clone();
    }
    s.save(&state.config_file)?;
    *lock(&state.settings) = s;
    Ok(app_info(app, state))
}

/// Files passed on the command line, by a second launch, or by macOS "Open with" (consumed once).
#[tauri::command]
fn take_pending_open(state: State<'_, AppState>) -> Vec<String> {
    std::mem::take(&mut *lock(&state.pending_open))
}

fn queue_open(app: &AppHandle, paths: Vec<PathBuf>) {
    let files: Vec<String> = paths.into_iter().filter(|p| p.is_file()).map(|p| path_string(&p)).collect();
    if files.is_empty() {
        return;
    }
    if let Some(state) = app.try_state::<AppState>() {
        lock(&state.pending_open).extend(files);
    }
    let _ = app.emit("open-pending", ());
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// File arguments (skipping flags), made absolute against `cwd`.
fn file_args(args: impl IntoIterator<Item = String>, cwd: &Path) -> Vec<PathBuf> {
    args.into_iter()
        .filter(|a| !a.starts_with('-'))
        .map(PathBuf::from)
        .map(|p| if p.is_absolute() { p } else { cwd.join(p) })
        .filter(|p| p.is_file())
        .collect()
}

// ---------- ffmpeg ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FormatInfo {
    format: plan::Format,
    unavailable: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolsStatus {
    ok: bool,
    error: Option<String>,
    version: Option<String>,
    ffmpeg: Option<String>,
    source: Option<tools::Source>,
    hardware: Vec<String>,
    formats: Vec<FormatInfo>,
    /// A download exists for this platform.
    can_download: bool,
    download_source: Option<&'static str>,
    /// Transition styles (`cut` is always possible) this ffmpeg build cannot make.
    unavailable_transitions: Vec<String>,
    /// `Effects` field names this ffmpeg build cannot do.
    unavailable_effects: Vec<String>,
}

#[tauri::command]
async fn tools_status(state: State<'_, AppState>) -> Res<ToolsStatus> {
    let custom = lock(&state.settings).ffmpeg_path.clone();
    let managed = tools::managed_dir(&state.data_dir);
    let row = fetch::current_row();
    let mut status = ToolsStatus {
        ok: false,
        error: None,
        version: None,
        ffmpeg: None,
        source: None,
        hardware: vec![],
        formats: vec![],
        can_download: row.is_some(),
        download_source: row.map(|r| r.source),
        unavailable_transitions: vec![],
        unavailable_effects: vec![],
    };
    match tools::detect(custom.as_deref().map(Path::new), &managed).await {
        Ok(t) => {
            let hw = tools::working_hw_encoders(&t).await;
            let caps = Caps { encoders: t.encoders.clone(), hw: hw.clone(), filters: t.filters.clone(), xfade: t.xfade.clone() };
            status.unavailable_transitions = plan::unavailable_transitions(&caps);
            status.unavailable_effects = plan::unavailable_effects(&caps);
            status.formats = plan::ALL_FORMATS.iter().map(|f| FormatInfo { format: *f, unavailable: plan::format_unavailable(*f, &caps) }).collect();
            status.ok = true;
            status.version = Some(t.version.clone());
            status.ffmpeg = Some(path_string(&t.ffmpeg));
            status.source = Some(t.source);
            status.hardware = hw;
            *lock(&state.caps) = caps;
            *lock(&state.tools) = Some(t);
        }
        Err(e) => {
            status.error = Some(e);
            *lock(&state.tools) = None;
        }
    }
    Ok(status)
}

#[tauri::command]
async fn install_ffmpeg(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    let row = fetch::current_row().ok_or("No ffmpeg download is available for this system")?;
    let flag = Arc::new(AtomicBool::new(false));
    *lock(&state.install_cancel) = Some(flag.clone());
    let dest = tools::managed_dir(&state.data_dir);
    let emit_app = app.clone();
    let r = tokio::task::spawn_blocking(move || {
        fetch::install(row, &dest, &flag, &mut |p| {
            let _ = emit_app.emit("ffmpeg-download", p);
        })
    })
    .await
    .map_err(|e| e.to_string())?;
    *lock(&state.install_cancel) = None;
    r.map(|_| ()).map_err(AppError::from)
}

/// Runs when the user clicks "Check for updates", and once at launch if they turned that on.
#[tauri::command]
async fn check_update() -> Res<update::UpdateStatus> {
    tokio::task::spawn_blocking(|| update::check(env!("CARGO_PKG_VERSION")))
        .await
        .map_err(|e| e.to_string())?
        .map_err(AppError::from)
}

#[tauri::command]
fn cancel_install(state: State<'_, AppState>) {
    if let Some(f) = lock(&state.install_cancel).as_ref() {
        f.store(true, Ordering::Relaxed);
    }
}

// ---------- clip list ----------

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ClipEntry {
    path: String,
    name: String,
    size: u64,
    modified: u64,
    created: u64,
    /// Folder relative to the searched location (search results only).
    folder: Option<String>,
    meta: Option<ClipMeta>,
    thumb: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct FolderEntry {
    path: String,
    name: String,
    clips: Option<u32>,
}

#[derive(Serialize)]
struct Listing {
    folders: Vec<FolderEntry>,
    clips: Vec<ClipEntry>,
}

fn entry_for(cache: &Cache, s: &FileStamp) -> ClipEntry {
    let key = library::cache_key(s);
    let meta = cache.read_meta(&key);
    let thumb = meta.as_ref().and_then(|m| m.thumb.as_ref()).map(|t| path_string(&cache.thumbs_dir().join(t)));
    ClipEntry {
        path: path_string(&s.path),
        name: s.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        size: s.size,
        modified: s.modified,
        created: s.created,
        folder: None,
        meta,
        thumb,
    }
}

/// Probe + thumbnail for one clip, cached on disk.
async fn ensure_meta(ffmpeg: &Path, ffprobe: &Path, cache: &Cache, s: &FileStamp) -> ClipMeta {
    let key = library::cache_key(s);
    if let Some(m) = cache.read_meta(&key) {
        return m;
    }
    let mut meta = match probe::probe(ffprobe, &s.path).await {
        Ok(p) => ClipMeta::from_probe(&p),
        Err(e) => ClipMeta { duration: 0.0, width: None, height: None, video_codec: None, thumb: None, error: Some(e) },
    };
    if meta.error.is_none() && meta.width.is_some() {
        let thumb = cache.thumb_path(&key);
        let _ = std::fs::create_dir_all(cache.thumbs_dir());
        // Many clips start black, so the thumbnail is the frame at ~10%, decoded exactly.
        let ok = grab_frame(ffmpeg, &s.path, library::thumb_time(meta.duration), (128, 72), &thumb, false).await
            || grab_frame(ffmpeg, &s.path, 0.0, (128, 72), &thumb, true).await;
        meta.thumb = ok.then(|| format!("{key}.jpg"));
    }
    let _ = cache.write_meta(&key, &meta);
    meta
}

/// One JPEG at `t`: keyframe-only first (fast) when `fast_first`, then a full decode, or the
/// other way round when the exact frame matters more than the speed.
async fn grab_frame(ffmpeg: &Path, input: &Path, t: f64, (w, h): (u32, u32), out: &Path, fast_first: bool) -> bool {
    for fast in [fast_first, !fast_first] {
        let _ = std::fs::remove_file(out);
        let args = library::frame_args(input, t, w, h, out, fast);
        if proc::run_quiet(ffmpeg, &args, Duration::from_secs(30)).await.is_ok() && out.is_file() {
            return true;
        }
    }
    false
}

/// Known durations from the cache, for the length sort.
fn cached_length(cache: &Cache) -> impl Fn(&FileStamp) -> Option<f64> + '_ {
    move |s| cache.read_meta(&library::cache_key(s)).filter(|m| m.error.is_none()).map(|m| m.duration)
}

/// Probe and thumbnail the clips that have no cached metadata yet (bounded concurrency); each
/// result arrives as a `clip-meta` event. Work queued for an older `generation` is dropped.
fn queue_meta(app: &AppHandle, state: &AppState, stamps: Vec<FileStamp>, generation: u64) {
    let Ok(t) = ffmpeg_tools(state) else { return };
    for s in stamps {
        let (app, t, cache, sem, gen) = (app.clone(), t.clone(), state.cache.clone(), state.thumbs.clone(), state.list_gen.clone());
        tauri::async_runtime::spawn(async move {
            // Not while a file is starting to play.
            while app.try_state::<AppState>().is_some_and(|s| lock(&s.last_open).is_some_and(|t| t.elapsed() < Duration::from_millis(1500))) {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            let Ok(_permit) = sem.acquire().await else { return };
            if gen.load(Ordering::SeqCst) != generation {
                return;
            }
            ensure_meta(&t.ffmpeg, &t.ffprobe, &cache, &s).await;
            let _ = app.emit("clip-meta", entry_for(&cache, &s));
        });
    }
}

/// Subfolders and video files directly in `dir`, sorted. Missing metadata and thumbnails are
/// produced in the background and arrive as `clip-meta` events. `fresh` starts a new location
/// (dropping background work for the previous one); expanding a folder passes `false`.
#[tauri::command]
async fn list_folder(app: AppHandle, state: State<'_, AppState>, dir: String, sort: library::Sort, fresh: bool) -> Res<Listing> {
    let dir = PathBuf::from(&dir);
    let _ = app.asset_protocol_scope().allow_directory(&dir, false);
    let cache = state.cache.clone();
    let (listing, entries) = tokio::task::spawn_blocking(move || {
        let listing = library::list_dir(&dir, sort, &cached_length(&cache))?;
        let entries: Vec<ClipEntry> = listing.clips.iter().map(|s| entry_for(&cache, s)).collect();
        Ok::<_, std::io::Error>((listing, entries))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| AppError::Message(format!("Cannot read folder: {e}")))?;
    let generation = if fresh { state.list_gen.fetch_add(1, Ordering::SeqCst) + 1 } else { state.list_gen.load(Ordering::SeqCst) };
    let missing = listing.clips.into_iter().zip(&entries).filter(|(_, e)| e.meta.is_none()).map(|(s, _)| s).collect();
    queue_meta(&app, &state, missing, generation);
    let folders = listing
        .folders
        .into_iter()
        .map(|f| FolderEntry { name: f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), path: path_string(&f.path), clips: f.clips })
        .collect();
    Ok(Listing { folders, clips: entries })
}

/// Clips anywhere under `dir` whose name contains `query`, sorted, capped.
#[tauri::command]
async fn search_folder(app: AppHandle, state: State<'_, AppState>, dir: String, query: String, sort: library::Sort) -> Res<Vec<ClipEntry>> {
    let cache = state.cache.clone();
    let hits = tokio::task::spawn_blocking(move || {
        let hits = library::search(Path::new(&dir), &query, sort, &cached_length(&cache), library::SEARCH_LIMITS);
        hits.into_iter()
            .map(|(s, rel)| {
                let mut e = entry_for(&cache, &s);
                e.folder = Some(path_string(&rel));
                (s, e)
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|e| e.to_string())?;
    let generation = state.list_gen.load(Ordering::SeqCst);
    let missing = hits.iter().filter(|(_, e)| e.meta.is_none()).take(100).map(|(s, _)| s.clone()).collect();
    queue_meta(&app, &state, missing, generation);
    Ok(hits.into_iter().map(|(_, e)| e).collect())
}

/// Remember the clip order and which folders are expanded in `dir`.
#[tauri::command]
fn save_list_state(state: State<'_, AppState>, dir: String, expanded: Vec<String>, sort: library::Sort) -> Res<()> {
    let mut s = lock(&state.settings);
    s.clip_sort = sort;
    if expanded.is_empty() {
        s.expanded.remove(&dir);
    } else {
        s.expanded.insert(dir, expanded);
    }
    s.save(&state.config_file)?;
    Ok(())
}

/// One clip's entry with metadata and thumbnail made now (export result card).
#[tauri::command]
async fn clip_entry(state: State<'_, AppState>, path: String) -> Res<ClipEntry> {
    let t = ffmpeg_tools(&state)?;
    let s = library::stamp(Path::new(&path))?;
    ensure_meta(&t.ffmpeg, &t.ffprobe, &state.cache, &s).await;
    Ok(entry_for(&state.cache, &s))
}

// ---------- opening media ----------

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct MediaSrc {
    /// "asset": `value` is a path for `convertFileSrc`; "http": `value` is a URL.
    kind: preview::SourceKind,
    value: String,
}

async fn media_server(state: &AppState) -> Res<&media::MediaServer> {
    state.media.get_or_try_init(media::MediaServer::start).await.map_err(|e| AppError::Message(format!("Media server: {e}")))
}

/// Where the webview can try `path`, best first. A source that cannot be set up is skipped.
async fn media_sources(app: &AppHandle, state: &AppState, path: &Path) -> Vec<MediaSrc> {
    let mut out = Vec::new();
    for kind in preview::source_order(std::env::consts::OS) {
        match kind {
            preview::SourceKind::Http => {
                if let Ok(server) = media_server(state).await {
                    out.push(MediaSrc { kind: *kind, value: server.url_for(path) });
                }
            }
            preview::SourceKind::Asset => {
                if app.asset_protocol_scope().allow_file(path).is_ok() {
                    out.push(MediaSrc { kind: *kind, value: path_string(path) });
                }
            }
        }
    }
    out
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OpenInfo {
    path: String,
    name: String,
    folder: Option<String>,
    /// Try these in order. Empty when the live preview is forced (`SNIP_PREVIEW=live`).
    sources: Vec<MediaSrc>,
    default_name: String,
}

/// Everything needed to start playing, without probing: this must return at once.
#[tauri::command]
async fn open_media(app: AppHandle, state: State<'_, AppState>, path: String) -> Res<OpenInfo> {
    let p = PathBuf::from(&path);
    std::fs::metadata(&p).map_err(|e| format!("Cannot open {path}: {e}"))?;
    *lock(&state.last_open) = Some(Instant::now());
    let sources = if std::env::var("SNIP_PREVIEW").as_deref() == Ok("live") { Vec::new() } else { media_sources(&app, &state, &p).await };
    Ok(OpenInfo {
        name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        folder: p.parent().map(path_string),
        default_name: plan::default_stem(&p),
        path,
        sources,
    })
}

/// The file's media facts (export planning, duration, fps, the live preview).
#[tauri::command]
async fn probe_media(state: State<'_, AppState>, path: String) -> Res<Probe> {
    let probe = probe_for(&state, Path::new(&path)).await?;
    if probe.video.is_none() {
        return Err("This file has no video".into());
    }
    Ok(probe)
}

/// Base URL of the live preview stream for `path` (the player appends `?t=<seconds>`).
#[tauri::command]
async fn live_source(state: State<'_, AppState>, path: String) -> Res<String> {
    let input = PathBuf::from(&path);
    let t = tools_ready(&state).await?;
    let probe = probe_for(&state, &input).await?;
    if probe.video.is_none() {
        return Err("This file has no video".into());
    }
    let gpu = lock(&state.settings).gpu;
    let hw = lock(&state.caps).hw.clone();
    let server = media_server(&state).await?;
    Ok(server.live_url(media::LiveSource { ffmpeg: t.ffmpeg, input, probe, encoders: preview::live_encoders(&hw, gpu) }))
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct StripFrame {
    path: String,
    index: usize,
    file: String,
}

/// Filmstrip frames for `path`: cached ones now, the rest arrive as `filmstrip` events.
#[tauri::command]
async fn filmstrip(app: AppHandle, state: State<'_, AppState>, path: String, duration: f64, count: usize) -> Res<Vec<Option<String>>> {
    let t = ffmpeg_tools(&state)?;
    let count = count.clamp(1, 120);
    let p = PathBuf::from(&path);
    let s = library::stamp(&p)?;
    let key = library::cache_key(&s);
    let cache = state.cache.clone();
    let frames: Vec<PathBuf> = (0..count).map(|i| cache.strip_frame(&key, count, i)).collect();
    let have: Vec<Option<String>> = frames.iter().map(|f| f.is_file().then(|| path_string(f))).collect();
    let generation = state.strip_gen.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(dir) = frames.first().and_then(|f| f.parent()) {
        std::fs::create_dir_all(dir)?;
    }
    let times = library::strip_times(duration, count);
    let mut slots: Vec<Option<(PathBuf, f64)>> = frames.into_iter().zip(times).map(Some).collect();
    // Coarse first, so a long file's strip fills evenly instead of left to right.
    for i in library::strip_order(count) {
        if have[i].is_some() {
            continue;
        }
        let Some((frame, t_at)) = slots[i].take() else { continue };
        let (app, ffmpeg, p, sem, gen, path) = (app.clone(), t.ffmpeg.clone(), p.clone(), state.strips.clone(), state.strip_gen.clone(), path.clone());
        tauri::async_runtime::spawn(async move {
            let Ok(_permit) = sem.acquire().await else { return };
            if gen.load(Ordering::SeqCst) != generation {
                return;
            }
            if grab_frame(&ffmpeg, &p, t_at, (160, 90), &frame, true).await {
                let _ = app.emit("filmstrip", StripFrame { path, index: i, file: path_string(&frame) });
            }
        });
    }
    Ok(have)
}

// ---------- export ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PlanPreview {
    summary: Option<plan::Summary>,
    ext: Option<&'static str>,
    /// The ffmpeg command(s) the export will run.
    command: Option<String>,
    error: Option<String>,
}

/// Probe `path`, reusing the last result while the file is unchanged.
async fn probe_for(state: &AppState, path: &Path) -> Res<Probe> {
    let stamp = library::stamp(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    if let Some((s, p)) = lock(&state.probes).get(path) {
        if *s == stamp {
            return Ok(p.clone());
        }
    }
    let t = tools_ready(state).await?;
    let p = probe::probe(&t.ffprobe, path).await?;
    let mut cache = lock(&state.probes);
    if cache.len() > 64 {
        cache.clear();
    }
    cache.insert(path.to_path_buf(), (stamp, p.clone()));
    Ok(p)
}

fn preview_of(r: Result<plan::Plan, String>, input: &Path) -> PlanPreview {
    match r {
        Ok(p) => PlanPreview { ext: Some(p.ext), command: Some(p.command_line(input, Path::new(&format!("output.{}", p.ext)))), summary: Some(p.summary), error: None },
        Err(e) => PlanPreview { summary: None, ext: None, command: None, error: Some(e) },
    }
}

/// What an export with these options would do (no work done).
#[tauri::command]
async fn plan_export(state: State<'_, AppState>, path: String, options: ExportOptions) -> Res<PlanPreview> {
    let probe = probe_for(&state, Path::new(&path)).await?;
    let caps = lock(&state.caps).clone();
    Ok(preview_of(plan::build(&probe, &options, &caps), Path::new(&path)))
}

/// A range of the open file, in seconds.
#[derive(Deserialize, Clone, Copy)]
struct Span {
    start: f64,
    end: f64,
    #[serde(default)]
    speed: Option<f64>,
    #[serde(default)]
    volume: Option<f64>,
}

/// What one output per range of `path` would do: one preview per range.
#[tauri::command]
async fn plan_segments(state: State<'_, AppState>, path: String, ranges: Vec<Span>, options: ExportOptions) -> Res<Vec<PlanPreview>> {
    let probe = probe_for(&state, Path::new(&path)).await?;
    let caps = lock(&state.caps).clone();
    Ok(ranges
        .iter()
        .map(|r| preview_of(plan::build(&probe, &ExportOptions { start: r.start, end: r.end, playback_speed: r.speed, volume: r.volume, ..options.clone() }, &caps), Path::new(&path)))
        .collect())
}

/// What exporting each of `paths` whole would do: one preview per file (an unreadable file gets its error).
#[tauri::command]
async fn plan_files(state: State<'_, AppState>, paths: Vec<String>, options: ExportOptions) -> Res<Vec<PlanPreview>> {
    let caps = lock(&state.caps).clone();
    let mut out = Vec::with_capacity(paths.len());
    for path in &paths {
        out.push(match probe_for(&state, Path::new(path)).await {
            Ok(probe) => preview_of(plan::build(&probe, &ExportOptions { start: 0.0, end: probe.duration, ..options.clone() }, &caps), Path::new(path)),
            Err(e) => PlanPreview { summary: None, ext: None, command: None, error: Some(e.to_string()) },
        });
    }
    Ok(out)
}

async fn probes_for(state: &AppState, pieces: &[plan::Piece]) -> Res<Vec<Probe>> {
    let mut v = Vec::with_capacity(pieces.len());
    for p in pieces {
        v.push(probe_for(state, &p.input).await?);
    }
    Ok(v)
}

/// What joining `pieces` into one output would do (no work done). The pieces may come from
/// different files.
#[tauri::command]
async fn plan_join(state: State<'_, AppState>, pieces: Vec<plan::Piece>, options: ExportOptions) -> Res<PlanPreview> {
    let probes = probes_for(&state, &pieces).await?;
    let caps = lock(&state.caps).clone();
    let refs: Vec<&Probe> = probes.iter().collect();
    let input = pieces.first().map(|p| p.input.clone()).unwrap_or_default();
    Ok(preview_of(plan::build_join(&pieces, &refs, &options, &caps), &input))
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ExportEvent {
    id: String,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    progress: Option<export::ExportProgress>,
    /// Every file made so far (all of them when done; the ones before a failure or cancel).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    outcomes: Vec<export::Outcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    log: Option<String>,
    /// Files of a batch that failed while the rest went on.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    failures: Vec<FileFailure>,
    copied: bool,
}

impl ExportEvent {
    fn new(id: &str, state: &'static str) -> Self {
        ExportEvent { id: id.into(), state, progress: None, outcomes: vec![], error: None, log: None, failures: vec![], copied: false }
    }
}

static NEXT_JOB: AtomicU64 = AtomicU64::new(1);

/// One export job: a file, a join of pieces, or one file per range.
#[derive(Clone)]
enum Job {
    One { path: PathBuf, probe: Probe },
    Join { pieces: Vec<plan::Piece>, probes: Vec<Probe> },
    Each { path: PathBuf, probe: Probe, ranges: Vec<Span> },
    /// Several files, each whole, one output each. A file that cannot be probed fails on its own.
    Files { files: Vec<(PathBuf, Result<Probe, String>)> },
}

/// A queued job as it was when added: later edits and settings changes do not reach it.
#[derive(Clone)]
struct Spec {
    job: Job,
    options: ExportOptions,
    caps: Caps,
    tools: Tools,
    out_dir: PathBuf,
    ext: &'static str,
    /// The names asked for: one stem, or one per file of a batch.
    wanted: Vec<String>,
    /// The stems reserved for the outputs.
    stems: Vec<String>,
    copy_on_finish: bool,
}

type JobQueue = queue::Queue<Arc<Spec>>;

impl Spec {
    /// Reserve output names that no file and no job in `taken` uses; the paths they will make.
    fn reserve(&mut self, taken: &HashSet<PathBuf>) -> Vec<PathBuf> {
        let wanted = match &self.job {
            Job::One { .. } | Job::Join { .. } => queue::Wanted::One(&self.wanted[0]),
            Job::Each { ranges, .. } => queue::Wanted::Numbered(&self.wanted[0], ranges.len()),
            Job::Files { .. } => queue::Wanted::Each(&self.wanted),
        };
        let (stems, paths) = queue::reserve(&self.out_dir, self.ext, &wanted, taken, |p| p.exists());
        self.stems = stems;
        paths
    }
}

fn emit_queue(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        let snapshot = lock(&state.queue).snapshot();
        let _ = app.emit("queue", snapshot);
    }
}

/// Start the next waiting job when nothing runs and the queue is not paused.
fn pump(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else { return };
    let next = lock(&state.queue).start_next();
    if let Some((id, spec, cancel)) = next {
        emit_queue(app);
        tauri::async_runtime::spawn(run_job(app.clone(), id, spec, cancel));
    }
}

/// Plan and snapshot a job, reserve its output names and queue it. Returns its id.
async fn enqueue(app: AppHandle, state: &AppState, job: Job, options: ExportOptions, name: String, summary: String) -> Res<String> {
    let tools = ffmpeg_tools(state)?;
    let caps = lock(&state.caps).clone();
    // Plan everything now so a bad option fails before any work starts.
    let ext = match &job {
        Job::One { probe, .. } => plan::build(probe, &options, &caps)?.ext,
        Job::Join { pieces, probes } => plan::build_join(pieces, &probes.iter().collect::<Vec<_>>(), &options, &caps)?.ext,
        Job::Each { probe, ranges, .. } => {
            if ranges.is_empty() {
                return Err("No segments".into());
            }
            let mut ext = "mp4";
            for (i, r) in ranges.iter().enumerate() {
                let o = ExportOptions { start: r.start, end: r.end, playback_speed: r.speed, volume: r.volume, ..options.clone() };
                ext = plan::build(probe, &o, &caps).map_err(|e| format!("File {}: {e}", i + 1))?.ext;
            }
            ext
        }
        Job::Files { files } => files.iter().find_map(|(_, p)| {
            let probe = p.as_ref().ok()?;
            plan::build(probe, &ExportOptions { start: 0.0, end: probe.duration, ..options.clone() }, &caps).ok()
        }).map_or("mp4", |p| p.ext),
    };
    let settings = lock(&state.settings).clone();
    let out_dir = settings.export_dir(state.videos_dir.as_deref(), &state.data_dir);
    let wanted = match &job {
        Job::Files { files } => files.iter().map(|(path, _)| plan::sanitize_stem(&plan::default_stem(path), ext)).collect(),
        _ => vec![plan::sanitize_stem(&name, ext)],
    };
    let mut spec = Spec { job, options, caps, tools, out_dir, ext, wanted, stems: vec![], copy_on_finish: settings.copy_on_finish };
    let id = format!("job{}", NEXT_JOB.fetch_add(1, Ordering::Relaxed));
    {
        let mut q = lock(&state.queue);
        let paths = spec.reserve(&q.reserved());
        let name = paths.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        q.add(id.clone(), queue::Meta { name, summary, items: paths.len() }, paths, Arc::new(spec));
    }
    emit_queue(&app);
    pump(&app);
    Ok(id)
}

/// Run one queued job to its end, record it and start the next.
async fn run_job(app: AppHandle, id: String, spec: Arc<Spec>, cancel: watch::Receiver<bool>) {
    let Spec { job, options, caps, tools: t, out_dir, ext: _, wanted: _, stems, copy_on_finish } = &*spec;
    let work = match app.try_state::<AppState>() {
        Some(state) => state.cache.work_dir().join(&id),
        None => return,
    };
    let emit = |e: ExportEvent| {
        let _ = app.emit("export", e);
    };
    emit(ExportEvent::new(&id, "running"));
    let mut last = Instant::now() - Duration::from_secs(1);
    let mut on = |p: export::ExportProgress| {
        if last.elapsed() >= Duration::from_millis(100) {
            last = Instant::now();
            emit(ExportEvent { progress: Some(p), ..ExportEvent::new(&id, "running") });
        }
    };
    let mut failures = Vec::new();
    let (outcomes, stopped, count) = match job {
        Job::One { path, probe } => match export::run(&t.ffmpeg, caps, path, probe, options, out_dir, &stems[0], &work, cancel, &mut on).await {
            Ok(o) => (vec![o], None, 1),
            Err(e) => (vec![], Some((0, e)), 1),
        },
        Job::Join { pieces, probes } => match export::run_join(&t.ffmpeg, caps, pieces, probes, options, out_dir, &stems[0], &work, cancel, &mut on).await {
            Ok(o) => (vec![o], None, 1),
            Err(e) => (vec![], Some((0, e)), 1),
        },
        Job::Each { path, probe, ranges } => {
            let list: Vec<export::Segment> = ranges.iter().map(|r| export::Segment { start: r.start, end: r.end, speed: r.speed, volume: r.volume }).collect();
            let r = export::run_segments(&t.ffmpeg, caps, path, probe, options, &list, out_dir, &stems[0], &work, cancel, &mut on).await;
            (r.outcomes, r.stopped, list.len())
        }
        Job::Files { files } => {
            let items: Vec<export::BatchItem> = files
                .iter()
                .zip(stems)
                .map(|((path, probe), stem)| export::BatchItem {
                    input: path,
                    probe: probe.as_ref().map_err(|e| e.clone()),
                    start: 0.0,
                    end: probe.as_ref().map_or(0.0, |p| p.duration),
                    stem: stem.clone(),
                    speed: None,
                    volume: None,
                })
                .collect();
            let r = export::run_items(&t.ffmpeg, caps, &items, options, out_dir, &work, true, cancel, &mut on).await;
            let name = |i: usize| files[i].0.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            failures = r.failed.into_iter().map(|(i, message)| FileFailure { name: name(i), message }).collect();
            (r.outcomes, r.stopped, files.len())
        }
    };
    let _ = app.asset_protocol_scope().allow_directory(out_dir, false);
    let event = match stopped {
        None if outcomes.is_empty() && !failures.is_empty() => {
            let error = failures.iter().map(|f| format!("{}: {}", f.name, f.message)).collect::<Vec<_>>().join("; ");
            ExportEvent { error: Some(error), failures, ..ExportEvent::new(&id, "failed") }
        }
        None => {
            let paths: Vec<PathBuf> = outcomes.iter().map(|o| o.output.clone()).collect();
            let copied = *copy_on_finish && copy_on_main(&app, paths).await.is_ok();
            ExportEvent { outcomes, failures, copied, ..ExportEvent::new(&id, "done") }
        }
        Some((_, RunError::Cancelled)) => ExportEvent { outcomes, ..ExportEvent::new(&id, "cancelled") },
        Some((i, RunError::Failed { message, log })) => {
            let error = if count > 1 { format!("File {} of {count}: {message}", i + 1) } else { message };
            ExportEvent { outcomes, error: Some(error), log: (!log.is_empty()).then_some(log), ..ExportEvent::new(&id, "failed") }
        }
    };
    let state = match event.state {
        "done" => queue::State::Done,
        "cancelled" => queue::State::Cancelled,
        _ => queue::State::Failed,
    };
    let ended = queue::Ended { outcomes: event.outcomes.clone(), error: event.error.clone(), failures: event.failures.clone(), copied: event.copied };
    if let Some(s) = app.try_state::<AppState>() {
        lock(&s.queue).finish(&id, state, ended);
    }
    emit(event);
    emit_queue(&app);
    pump(&app);
}

/// Add a one-file export to the queue.
#[tauri::command]
async fn start_export(app: AppHandle, state: State<'_, AppState>, path: String, options: ExportOptions, name: String, summary: String) -> Res<String> {
    let probe = probe_for(&state, Path::new(&path)).await?;
    enqueue(app, &state, Job::One { path: PathBuf::from(path), probe }, options, name, summary).await
}

/// Add a join of `pieces` (of one or more files) into one output to the queue.
#[tauri::command]
async fn start_join(app: AppHandle, state: State<'_, AppState>, pieces: Vec<plan::Piece>, options: ExportOptions, name: String, summary: String) -> Res<String> {
    let probes = probes_for(&state, &pieces).await?;
    enqueue(app, &state, Job::Join { pieces, probes }, options, name, summary).await
}

/// Which of `paths` no longer exist.
#[tauri::command]
fn missing_files(paths: Vec<String>) -> Vec<String> {
    paths.into_iter().filter(|p| !Path::new(p).is_file()).collect()
}

/// Queue one output per range of `path`, named `<name>-1`, `<name>-2`, …
#[tauri::command]
async fn start_segments(app: AppHandle, state: State<'_, AppState>, path: String, ranges: Vec<Span>, mut options: ExportOptions, name: String, summary: String) -> Res<String> {
    // Speed and volume belong to each range here.
    (options.playback_speed, options.volume) = (None, None);
    let probe = probe_for(&state, Path::new(&path)).await?;
    enqueue(app, &state, Job::Each { path: PathBuf::from(path), probe, ranges }, options, name, summary).await
}

/// Queue one output per file, each whole, named `<name>-clip`; the size goal applies to each.
#[tauri::command]
async fn start_files(app: AppHandle, state: State<'_, AppState>, paths: Vec<String>, options: ExportOptions, summary: String) -> Res<String> {
    if paths.is_empty() {
        return Err("No files selected".into());
    }
    let mut files = Vec::with_capacity(paths.len());
    for path in paths {
        let probe = probe_for(&state, Path::new(&path)).await.map_err(|e| e.to_string());
        files.push((PathBuf::from(path), probe));
    }
    enqueue(app, &state, Job::Files { files }, options, String::new(), summary).await
}

/// Save the frame at `time` seconds as a PNG in the export folder. Returns the file and whether
/// it went on the clipboard.
#[tauri::command]
async fn save_frame(app: AppHandle, state: State<'_, AppState>, path: String, time: f64) -> Res<SavedFrame> {
    let t = tools_ready(&state).await?;
    let input = PathBuf::from(&path);
    let settings = lock(&state.settings).clone();
    let out_dir = settings.export_dir(state.videos_dir.as_deref(), &state.data_dir);
    let id = NEXT_JOB.fetch_add(1, Ordering::Relaxed);
    let work = state.cache.work_dir().join(format!("frame{id}"));
    std::fs::create_dir_all(&work).map_err(|e| format!("Cannot create a work folder: {e}"))?;
    let tmp = work.join("frame.png");
    let mut ran = proc::run_quiet(&t.ffmpeg, &grab::grab_args(&input, time, &tmp), Duration::from_secs(60)).await;
    if ran.is_ok() && !tmp.is_file() {
        // At or past the last frame: take the end of the file instead.
        ran = proc::run_quiet(&t.ffmpeg, &grab::grab_end_args(&input, &tmp), Duration::from_secs(60)).await;
    }
    let moved = ran.and_then(|()| {
        if !tmp.is_file() {
            return Err("ffmpeg found no frame at that time".to_string());
        }
        std::fs::create_dir_all(&out_dir).map_err(|e| format!("Cannot create {}: {e}", out_dir.display()))?;
        let output = plan::unique_path(&out_dir, &grab::grab_stem(&input, time), "png", |p| p.exists());
        export::move_file(&tmp, &output).map_err(|e| format!("Cannot save {}: {e}", output.display()))?;
        Ok(output)
    });
    let _ = std::fs::remove_dir_all(&work);
    let output = moved?;
    let _ = app.asset_protocol_scope().allow_directory(&out_dir, false);
    let copied = settings.copy_on_finish && copy_on_main(&app, vec![output.clone()]).await.is_ok();
    Ok(SavedFrame { name: output.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), path: path_string(&output), copied })
}

#[derive(Serialize)]
struct SavedFrame {
    name: String,
    path: String,
    copied: bool,
}

// ---------- the queue ----------

#[tauri::command]
fn queue_list(state: State<'_, AppState>) -> queue::Snapshot {
    lock(&state.queue).snapshot()
}

/// Cancel a waiting job, or stop the running one (its partial files are removed).
#[tauri::command]
fn queue_cancel(app: AppHandle, state: State<'_, AppState>, id: String) {
    if lock(&state.queue).cancel(&id) == queue::Cancel::Dropped {
        emit_queue(&app);
    }
}

/// Drop a finished job from the list.
#[tauri::command]
fn queue_remove(app: AppHandle, state: State<'_, AppState>, id: String) {
    if lock(&state.queue).remove(&id) {
        emit_queue(&app);
    }
}

/// Move a waiting job up (-1) or down (1) among the waiting ones.
#[tauri::command]
fn queue_move(app: AppHandle, state: State<'_, AppState>, id: String, dir: i32) {
    if lock(&state.queue).move_by(&id, dir) {
        emit_queue(&app);
    }
}

/// Put a failed or cancelled job back in the line, with output names reserved afresh.
#[tauri::command]
fn queue_retry(app: AppHandle, state: State<'_, AppState>, id: String) {
    {
        let mut q = lock(&state.queue);
        let taken = q.reserved();
        let Some(e) = q.entry_mut(&id).filter(|e| matches!(e.state, queue::State::Failed | queue::State::Cancelled)) else { return };
        let mut spec = (*e.job).clone();
        e.reserved = spec.reserve(&taken);
        e.job = Arc::new(spec);
        q.retry(&id);
    }
    emit_queue(&app);
    pump(&app);
}

/// Pause (the running job finishes, nothing new starts) or resume the queue.
#[tauri::command]
fn queue_pause(app: AppHandle, state: State<'_, AppState>, paused: bool) {
    lock(&state.queue).set_paused(paused);
    emit_queue(&app);
    pump(&app);
}

#[tauri::command]
fn queue_clear_finished(app: AppHandle, state: State<'_, AppState>) {
    lock(&state.queue).clear_finished();
    emit_queue(&app);
}

/// Close the window; with jobs waiting or running the UI is asked to confirm first.
#[tauri::command]
fn request_quit(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.close();
    }
}

/// Stop every job (partial files are removed) and exit.
#[tauri::command]
async fn quit_app(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    {
        let mut q = lock(&state.queue);
        q.set_paused(true);
        q.cancel_all();
    }
    for _ in 0..100 {
        if !lock(&state.queue).is_running() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    app.exit(0);
    Ok(())
}
// ---------- files ----------

/// Clipboard access runs on the main thread (required by macOS' pasteboard, harmless elsewhere).
async fn copy_on_main(app: &AppHandle, paths: Vec<PathBuf>) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(clip::copy_files(&paths));
    })
    .map_err(|e| e.to_string())?;
    rx.await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn copy_file(app: AppHandle, path: String) -> Res<()> {
    copy_on_main(&app, vec![PathBuf::from(path)]).await.map_err(AppError::from)
}

/// Every file on the clipboard at once.
#[tauri::command]
async fn copy_files(app: AppHandle, paths: Vec<String>) -> Res<()> {
    copy_on_main(&app, paths.into_iter().map(PathBuf::from).collect()).await.map_err(AppError::from)
}

#[tauri::command]
fn reveal(path: String) -> Res<()> {
    tauri_plugin_opener::reveal_item_in_dir(&path).map_err(|e| AppError::Message(e.to_string()))
}

#[tauri::command]
fn open_path(path: String) -> Res<()> {
    tauri_plugin_opener::open_path(&path, None::<&str>).map_err(|e| AppError::Message(e.to_string()))
}

#[tauri::command]
fn trash_file(path: String) -> Res<()> {
    trash::delete(&path).map_err(|e| AppError::Message(format!("Could not move to trash: {e}")))
}

#[tauri::command]
fn ensure_dir(path: String) -> Res<()> {
    std::fs::create_dir_all(&path).map_err(|e| AppError::Message(format!("Cannot create {path}: {e}")))
}

// ---------- renaming and moving ----------

/// Rename a clip within its folder; returns the new path.
#[tauri::command]
fn rename_file(path: String, name: String) -> Res<String> {
    Ok(path_string(&files::rename(Path::new(&path), &name)?))
}

/// Move clips into a folder without overwriting; the report says what moved and what stayed.
#[tauri::command]
fn move_files(paths: Vec<String>, dir: String) -> Res<files::MoveReport> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    Ok(files::move_into(&paths, Path::new(&dir))?)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cwd = std::env::current_dir().unwrap_or_default();
    let initial = file_args(std::env::args().skip(1), &cwd);
    let app = tauri::Builder::default()
        // Must be first: a second launch forwards its file arguments here and exits.
        .plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            queue_open(app, file_args(argv.into_iter().skip(1), Path::new(&cwd)));
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        // Jobs waiting or running: the UI asks before the window goes.
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                if app.try_state::<AppState>().is_some_and(|s| lock(&s.queue).unfinished() > 0) {
                    api.prevent_close();
                    let _ = app.emit("quit-requested", ());
                }
            }
        })
        .setup(move |app| {
            let config_file = app.path().app_config_dir()?.join("settings.json");
            // Carry settings over from the identifier used before 0.3.0.
            let old = config_file.parent().and_then(Path::parent).map(|d| d.join("dev.tinytools.snip").join("settings.json"));
            if let Some(old) = old.filter(|o| o.is_file() && !config_file.exists()) {
                let _ = config_file.parent().map(std::fs::create_dir_all);
                let _ = std::fs::copy(old, &config_file);
            }
            let data_dir = app.path().app_data_dir()?;
            let cache = Cache { root: app.path().app_cache_dir()? };
            std::fs::create_dir_all(&cache.root)?;
            let _ = std::fs::remove_dir_all(cache.work_dir());
            let _ = std::fs::remove_dir_all(cache.root.join("proxies"));
            let _ = app.asset_protocol_scope().allow_directory(&cache.root, true);
            let prune = cache.clone();
            std::thread::spawn(move || prune.prune(Duration::from_secs(60 * 60 * 24 * 60)));
            let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
            app.manage(AppState {
                settings: Mutex::new(Settings::load(&config_file)),
                config_file,
                data_dir,
                videos_dir: dirs::video_dir(),
                cache,
                tools: Mutex::new(None),
                caps: Mutex::new(Caps::default()),
                probes: Mutex::new(HashMap::new()),
                pending_open: Mutex::new(initial.iter().map(|p| path_string(p)).collect()),
                last_open: Mutex::new(None),
                list_gen: Arc::default(),
                strip_gen: Arc::default(),
                thumbs: Arc::new(Semaphore::new((cpus / 2).clamp(2, 4))),
                strips: Arc::new(Semaphore::new((cpus / 2).clamp(2, 6))),
                queue: Mutex::new(JobQueue::default()),
                install_cancel: Mutex::new(None),
                media: tokio::sync::OnceCell::new(),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            save_settings,
            take_pending_open,
            tools_status,
            install_ffmpeg,
            cancel_install,
            check_update,
            list_folder,
            search_folder,
            save_list_state,
            clip_entry,
            open_media,
            probe_media,
            live_source,
            filmstrip,
            plan_export,
            plan_segments,
            plan_join,
            plan_files,
            missing_files,
            start_export,
            start_join,
            start_segments,
            start_files,
            save_frame,
            queue_list,
            queue_cancel,
            queue_remove,
            queue_move,
            queue_retry,
            queue_pause,
            queue_clear_finished,
            request_quit,
            quit_app,
            copy_file,
            copy_files,
            reveal,
            open_path,
            trash_file,
            ensure_dir,
            rename_file,
            move_files
        ])
        .build(tauri::generate_context!())
        .expect("error while building application");
    app.run(|_app, _event| {
        // macOS delivers "Open with" / double-clicked files as an event, not as arguments.
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { urls } = &_event {
            queue_open(_app, urls.iter().filter_map(|u| u.to_file_path().ok()).collect());
        }
    });
}

#[cfg(test)]
mod testutil {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A fresh, empty directory under the system temp dir.
    pub fn temp_dir(name: &str) -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!("snip-test-{name}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("temp dir");
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_args_resolve_against_cwd() {
        let dir = testutil::temp_dir("args");
        std::fs::write(dir.join("a clip.mp4"), b"x").unwrap();
        let got = file_args(["--flag".into(), "a clip.mp4".into(), "missing.mp4".into()], &dir);
        assert_eq!(got, vec![dir.join("a clip.mp4")]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
