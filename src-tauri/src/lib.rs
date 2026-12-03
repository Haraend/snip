mod clip;
mod export;
mod fetch;
mod library;
#[cfg(target_os = "linux")]
mod media;
mod plan;
mod preview;
mod probe;
mod proc;
mod settings;
mod tools;
#[cfg(test)]
mod e2e;

use serde::Serialize;
use std::collections::HashMap;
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
    /// Bumped when the clip list changes folder; stale thumbnail work stops.
    list_gen: Arc<AtomicU64>,
    strip_gen: Arc<AtomicU64>,
    thumbs: Arc<Semaphore>,
    strips: Arc<Semaphore>,
    exports: Mutex<HashMap<String, watch::Sender<bool>>>,
    proxy_cancel: Mutex<Option<watch::Sender<bool>>>,
    install_cancel: Mutex<Option<Arc<AtomicBool>>>,
    #[cfg(target_os = "linux")]
    media: tokio::sync::OnceCell<media::MediaServer>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn ffmpeg_tools(state: &AppState) -> Res<Tools> {
    lock(&state.tools).clone().ok_or_else(|| AppError::Message("ffmpeg is not available".into()))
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
    };
    match tools::detect(custom.as_deref().map(Path::new), &managed).await {
        Ok(t) => {
            let hw = tools::working_hw_encoders(&t).await;
            let caps = Caps { encoders: t.encoders.clone(), hw: hw.clone() };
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
        let ok = grab_frame(ffmpeg, &s.path, library::thumb_time(meta.duration), (128, 72), &thumb).await
            || grab_frame(ffmpeg, &s.path, 0.0, (128, 72), &thumb).await;
        meta.thumb = ok.then(|| format!("{key}.jpg"));
    }
    let _ = cache.write_meta(&key, &meta);
    meta
}

/// One JPEG at `t`: keyframe-only first (fast), then a full decode when that finds no frame.
async fn grab_frame(ffmpeg: &Path, input: &Path, t: f64, (w, h): (u32, u32), out: &Path) -> bool {
    for fast in [true, false] {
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
    kind: &'static str,
    value: String,
}

async fn media_src(app: &AppHandle, state: &AppState, path: &Path) -> Res<MediaSrc> {
    #[cfg(target_os = "linux")]
    if std::env::var("SNIP_MEDIA").as_deref() != Ok("asset") {
        let server = state.media.get_or_try_init(media::MediaServer::start).await.map_err(|e| format!("Media server: {e}"))?;
        return Ok(MediaSrc { kind: "http", value: server.url_for(path) });
    }
    let _ = state;
    app.asset_protocol_scope().allow_file(path).map_err(|e| e.to_string())?;
    Ok(MediaSrc { kind: "asset", value: path_string(path) })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MediaInfo {
    path: String,
    name: String,
    folder: Option<String>,
    probe: Probe,
    src: MediaSrc,
    /// Play this instead of `src` (an existing proxy, or one is needed).
    proxy: Option<MediaSrc>,
    needs_proxy: bool,
    default_name: String,
}

fn proxy_path(cache: &Cache, s: &FileStamp) -> PathBuf {
    cache.proxies_dir().join(format!("{}.mp4", library::cache_key(s)))
}

#[tauri::command]
async fn open_media(app: AppHandle, state: State<'_, AppState>, path: String) -> Res<MediaInfo> {
    let p = PathBuf::from(&path);
    let stamp = library::stamp(&p).map_err(|e| format!("Cannot open {path}: {e}"))?;
    let probe = probe_for(&state, &p).await?;
    if probe.video.is_none() {
        return Err("This file has no video".into());
    }
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
    let needs_proxy = !preview::direct_playable(&probe, ext, std::env::consts::OS);
    let existing = proxy_path(&state.cache, &stamp);
    let proxy = if existing.is_file() { Some(media_src(&app, &state, &existing).await?) } else { None };
    Ok(MediaInfo {
        name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        folder: p.parent().map(path_string),
        src: media_src(&app, &state, &p).await?,
        default_name: plan::default_stem(&p),
        path,
        probe,
        proxy,
        needs_proxy,
    })
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ProxyProgress {
    path: String,
    percent: Option<f64>,
}

/// Make (or reuse) a playable MP4 for `path`. Remux for H.264, else a 720p transcode;
/// `transcode` forces the latter (used when a remuxed proxy still did not play).
#[tauri::command]
async fn make_proxy(app: AppHandle, state: State<'_, AppState>, path: String, transcode: bool) -> Res<MediaSrc> {
    let t = ffmpeg_tools(&state)?;
    let p = PathBuf::from(&path);
    let stamp = library::stamp(&p)?;
    let out = proxy_path(&state.cache, &stamp);
    if out.is_file() && !transcode {
        return media_src(&app, &state, &out).await;
    }
    let probe = probe_for(&state, &p).await?;
    let (tx, mut rx) = watch::channel(false);
    if let Some(old) = lock(&state.proxy_cancel).replace(tx) {
        let _ = old.send(true);
    }
    std::fs::create_dir_all(state.cache.proxies_dir())?;
    let part = out.with_extension("mp4.part");
    let modes = if transcode { vec![preview::ProxyMode::Transcode] } else { vec![preview::proxy_mode(&probe, false), preview::ProxyMode::Transcode] };
    let mut last_err = String::new();
    let duration = probe.duration;
    for mode in modes.into_iter().fold(Vec::new(), |mut v, m| {
        if !v.contains(&m) {
            v.push(m);
        }
        v
    }) {
        let args = preview::proxy_args(&probe, mode, &p, &part);
        let (a2, path2) = (app.clone(), path.clone());
        let r = proc::run_ffmpeg(&t.ffmpeg, &args, &state.cache.root, &mut rx, &mut |tick| {
            let percent = (duration > 0.0).then(|| (tick.out_time / duration).clamp(0.0, 1.0));
            let _ = a2.emit("proxy-progress", ProxyProgress { path: path2.clone(), percent });
        })
        .await;
        match r {
            Ok(()) => {
                std::fs::rename(&part, &out)?;
                library::trim_dir(&state.cache.proxies_dir(), 8_000_000_000, Some(&out));
                return media_src(&app, &state, &out).await;
            }
            Err(RunError::Cancelled) => {
                let _ = std::fs::remove_file(&part);
                return Err("Cancelled".into());
            }
            Err(RunError::Failed { message, .. }) => {
                let _ = std::fs::remove_file(&part);
                last_err = message;
            }
        }
    }
    Err(format!("Could not prepare a preview: {last_err}").into())
}

#[tauri::command]
fn cancel_proxy(state: State<'_, AppState>) {
    if let Some(tx) = lock(&state.proxy_cancel).take() {
        let _ = tx.send(true);
    }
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
    for (i, (frame, t_at)) in frames.into_iter().zip(times).enumerate() {
        if have[i].is_some() {
            continue;
        }
        let (app, ffmpeg, p, sem, gen, path) = (app.clone(), t.ffmpeg.clone(), p.clone(), state.strips.clone(), state.strip_gen.clone(), path.clone());
        tauri::async_runtime::spawn(async move {
            let Ok(_permit) = sem.acquire().await else { return };
            if gen.load(Ordering::SeqCst) != generation {
                return;
            }
            if grab_frame(&ffmpeg, &p, t_at, (160, 90), &frame).await {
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
    let t = ffmpeg_tools(state)?;
    let p = probe::probe(&t.ffprobe, path).await?;
    let mut cache = lock(&state.probes);
    if cache.len() > 64 {
        cache.clear();
    }
    cache.insert(path.to_path_buf(), (stamp, p.clone()));
    Ok(p)
}

/// What an export with these options would do (no work done).
#[tauri::command]
async fn plan_export(state: State<'_, AppState>, path: String, options: ExportOptions) -> Res<PlanPreview> {
    let probe = probe_for(&state, Path::new(&path)).await?;
    let caps = lock(&state.caps).clone();
    Ok(match plan::build(&probe, &options, &caps) {
        Ok(p) => PlanPreview { ext: Some(p.ext), summary: Some(p.summary), error: None },
        Err(e) => PlanPreview { summary: None, ext: None, error: Some(e) },
    })
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ExportEvent {
    id: String,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    progress: Option<export::ExportProgress>,
    #[serde(skip_serializing_if = "Option::is_none")]
    outcome: Option<export::Outcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    log: Option<String>,
    copied: bool,
}

impl ExportEvent {
    fn new(id: &str, state: &'static str) -> Self {
        ExportEvent { id: id.into(), state, progress: None, outcome: None, error: None, log: None, copied: false }
    }
}

static NEXT_JOB: AtomicU64 = AtomicU64::new(1);

#[tauri::command]
async fn start_export(app: AppHandle, state: State<'_, AppState>, path: String, options: ExportOptions, name: String) -> Res<String> {
    let t = ffmpeg_tools(&state)?;
    let input = PathBuf::from(&path);
    let probe = probe_for(&state, &input).await?;
    let caps = lock(&state.caps).clone();
    let preview = plan::build(&probe, &options, &caps)?;
    let settings = lock(&state.settings).clone();
    let out_dir = settings.export_dir(state.videos_dir.as_deref(), &state.data_dir);
    let stem = plan::sanitize_stem(&name, preview.ext);
    let id = format!("job{}", NEXT_JOB.fetch_add(1, Ordering::Relaxed));
    let work = state.cache.work_dir().join(&id);
    let (tx, rx) = watch::channel(false);
    lock(&state.exports).insert(id.clone(), tx);
    let job = id.clone();
    tauri::async_runtime::spawn(async move {
        let emit = |e: ExportEvent| {
            let _ = app.emit("export", e);
        };
        emit(ExportEvent::new(&job, "running"));
        let mut last = Instant::now() - Duration::from_secs(1);
        let mut on = |p: export::ExportProgress| {
            if last.elapsed() >= Duration::from_millis(100) {
                last = Instant::now();
                emit(ExportEvent { progress: Some(p), ..ExportEvent::new(&job, "running") });
            }
        };
        let r = export::run(&t.ffmpeg, &caps, &input, &probe, &options, &out_dir, &stem, &work, rx, &mut on).await;
        if let Some(state) = app.try_state::<AppState>() {
            lock(&state.exports).remove(&job);
        }
        emit(match r {
            Ok(o) => {
                let _ = app.asset_protocol_scope().allow_directory(&out_dir, false);
                let copied = settings.copy_on_finish && copy_on_main(&app, o.output.clone()).await.is_ok();
                ExportEvent { outcome: Some(o), copied, ..ExportEvent::new(&job, "done") }
            }
            Err(RunError::Cancelled) => ExportEvent::new(&job, "cancelled"),
            Err(RunError::Failed { message, log }) => {
                ExportEvent { error: Some(message), log: (!log.is_empty()).then_some(log), ..ExportEvent::new(&job, "failed") }
            }
        });
    });
    Ok(id)
}

#[tauri::command]
fn cancel_export(state: State<'_, AppState>, id: String) {
    if let Some(tx) = lock(&state.exports).get(&id) {
        let _ = tx.send(true);
    }
}

// ---------- files ----------

/// Clipboard access runs on the main thread (required by macOS' pasteboard, harmless elsewhere).
async fn copy_on_main(app: &AppHandle, path: PathBuf) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(clip::copy_file(&path));
    })
    .map_err(|e| e.to_string())?;
    rx.await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn copy_file(app: AppHandle, path: String) -> Res<()> {
    copy_on_main(&app, PathBuf::from(path)).await.map_err(AppError::from)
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
        .setup(move |app| {
            let config_file = app.path().app_config_dir()?.join("settings.json");
            let data_dir = app.path().app_data_dir()?;
            let cache = Cache { root: app.path().app_cache_dir()? };
            std::fs::create_dir_all(&cache.root)?;
            let _ = std::fs::remove_dir_all(cache.work_dir());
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
                list_gen: Arc::default(),
                strip_gen: Arc::default(),
                thumbs: Arc::new(Semaphore::new((cpus / 2).clamp(2, 4))),
                strips: Arc::new(Semaphore::new((cpus / 2).clamp(2, 6))),
                exports: Mutex::new(HashMap::new()),
                proxy_cancel: Mutex::new(None),
                install_cancel: Mutex::new(None),
                #[cfg(target_os = "linux")]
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
            list_folder,
            search_folder,
            save_list_state,
            clip_entry,
            open_media,
            make_proxy,
            cancel_proxy,
            filmstrip,
            plan_export,
            start_export,
            cancel_export,
            copy_file,
            reveal,
            open_path,
            trash_file,
            ensure_dir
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
