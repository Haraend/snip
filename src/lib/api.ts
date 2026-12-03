import { convertFileSrc, invoke } from "@tauri-apps/api/core";

export type Level = "high" | "medium" | "low";
export type Goal =
  | { kind: "size"; mb: number }
  | { kind: "quality"; level: Level }
  | { kind: "crf"; value: number }
  | { kind: "bitrate"; kbps: number }
  | { kind: "copy" };
export type Format = "mp4-h264" | "mp4-h265" | "mp4-av1" | "webm-vp9" | "gif" | "mp3" | "m4a";
export type Speed = "fastest" | "balanced" | "smallest";
export type Container = "mp4" | "mkv" | "webm" | "mov";
export type AudioCodec = "auto" | "aac" | "opus" | "mp3" | "copy";
export type Channels = "auto" | "mono" | "stereo";
export interface Crop {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export type TransitionStyle = "cut" | "crossfade" | "black" | "flash" | "whip" | "zoom" | "glitch";
export interface Transition {
  style: TransitionStyle;
  seconds: number;
  /** "videos": between reel videos only; "all": between every two segments. */
  scope: "videos" | "all";
}
/** How a picture is brought to another shape: cut to it, or shown whole over a blurred copy of itself. */
export type Fill = "crop" | "blur";
export type AudioMode = "mix" | "separate";
export interface Effects {
  fadeIn: number;
  fadeOut: number;
  bars: boolean;
  pop: boolean;
  sharpen: boolean;
  /** Output shape, "W:H" (positive numbers, 4:1 to 1:4); null keeps the source's. */
  aspect: string | null;
  fill: Fill;
  /** Where the aspect crop sits (x, y: 0..1 from the top-left) and its zoom (1..8); only for fill crop. */
  frame: { x: number; y: number; zoom: number };
}

/** Everything about an export except the selection and the audio tracks. */
export interface ExportSettings {
  goal: Goal;
  resolution: string;
  fps: string;
  format: Format;
  speed: Speed;
  /** "auto", "cpu" or an encoder name. */
  encoder: string;
  passes: 1 | 2;
  width: number | null;
  height: number | null;
  rotate: 0 | 90 | 180 | 270;
  flipH: boolean;
  flipV: boolean;
  crop: Crop | null;
  audioCodec: AudioCodec;
  audioKbps: number | null;
  channels: Channels;
  gainDb: number;
  normalize: boolean;
  container: Container | null;
  /** Several ticked tracks: mixed into one, or each kept as its own track. */
  audioMode: AudioMode;
  effects: Effects;
}

export interface SavedPreset {
  name: string;
  settings: ExportSettings;
}

/** Saved between sessions (no selection). */
export interface ExportPrefs extends ExportSettings {
  presets: SavedPreset[];
  /** How joined pieces are joined. */
  transition: Transition;
  /** Old preference (from before transitions); read once to migrate. */
  reelFade?: { on: boolean; seconds: number };
}

/** One range of the open file, with the segment's speed and volume when they are not 1. */
export interface Range {
  start: number;
  end: number;
  speed?: number;
  volume?: number;
}

/** One range of one input file; a join concatenates a list of these in order. */
export interface Piece extends Range {
  input: string;
}

export interface ExportOptions extends ExportSettings {
  start: number;
  end: number;
  /** Audio tracks to include; empty is none, null is all. */
  audio: number[] | null;
  gpu: boolean;
  /** Joins: how pieces are joined; absent is a hard cut. */
  transition?: Transition;
  /** Single export: playback speed of the selection, 0.25-4. (`speed` is already the encoder preset.) */
  playbackSpeed?: number;
  /** Single export: volume of the selection, 0-2. */
  volume?: number;
}

/** Whole-file exports: the settings, every audio track, no selection. */
export type FilesOptions = ExportSettings & { gpu: boolean; playbackSpeed: number; volume: number };

export interface Settings {
  folders: string[] | null;
  outputDir: string | null;
  ffmpegPath: string | null;
  copyOnFinish: boolean;
  gpu: boolean;
  checkUpdatesOnStart: boolean;
  export: ExportPrefs | null;
  clipSort: ClipSort;
  expanded: Record<string, string[]>;
}

export type SortKey = "modified" | "created" | "name" | "size" | "length";

export interface ClipSort {
  key: SortKey;
  desc: boolean;
}

export interface SizePreset {
  mb: number;
}

export interface AppInfo {
  version: string;
  os: string;
  settings: Settings;
  folders: string[];
  exportDir: string;
  videosDir: string | null;
  sizePresets: SizePreset[];
}

export interface ToolsStatus {
  ok: boolean;
  error: string | null;
  version: string | null;
  ffmpeg: string | null;
  source: "custom" | "managed" | "system" | null;
  hardware: string[];
  formats: { format: Format; unavailable: string | null }[];
  /** TransitionStyle names this ffmpeg build cannot make. */
  unavailableTransitions?: string[];
  /** Effects field names this ffmpeg build cannot make. */
  unavailableEffects?: string[];
  canDownload: boolean;
  downloadSource: string | null;
}

export interface FetchProgress {
  phase: "download" | "extract";
  part: number;
  parts: number;
  done: number;
  total: number | null;
}

export interface ClipMeta {
  duration: number;
  width: number | null;
  height: number | null;
  videoCodec: string | null;
  thumb: string | null;
  error: string | null;
}

export interface ClipEntry {
  path: string;
  name: string;
  size: number;
  modified: number;
  created: number;
  /** Folder relative to the searched location (search results only). */
  folder: string | null;
  meta: ClipMeta | null;
  thumb: string | null;
}

export interface FolderEntry {
  path: string;
  name: string;
  /** Clips directly inside; null when the folder cannot be read. */
  clips: number | null;
}

export interface Listing {
  folders: FolderEntry[];
  clips: ClipEntry[];
}

export interface MediaSrc {
  kind: "asset" | "http";
  value: string;
}

export interface AudioTrack {
  codec: string;
  channels: number;
  sampleRate: number;
  bitrate: number | null;
  title: string | null;
}

export interface Probe {
  duration: number;
  startTime: number;
  format: string;
  size: number;
  bitrate: number | null;
  video: { codec: string; width: number; height: number; fps: number; pixFmt: string; rotation: number; bitrate: number | null } | null;
  audio: AudioTrack[];
}

export interface OpenInfo {
  path: string;
  name: string;
  folder: string | null;
  /** Try in order; empty when the live preview is forced. */
  sources: MediaSrc[];
  defaultName: string;
}

export interface MediaInfo extends OpenInfo {
  probe: Probe;
}

export interface Summary {
  action: string;
  encoder: string;
  width: number | null;
  height: number | null;
  fps: number | null;
  videoKbps: number | null;
  audioKbps: number | null;
  length: number;
  estimatedBytes: number | null;
  estimateExact: boolean;
  copyFits: boolean;
  copyBytes: number | null;
  /** Audio tracks the output will really have; absent from older backends. */
  audioTracks?: number;
}

export interface PlanPreview {
  summary: Summary | null;
  ext: string | null;
  command: string | null;
  error: string | null;
}

export interface ExportProgress {
  percent: number;
  speed: number | null;
  eta: number | null;
  stage: string;
  /** 1-based file being made, of `items`. */
  item: number;
  items: number;
}

export interface Outcome {
  output: string;
  size: number;
  length: number;
  encoder: string;
  retries: number;
  note: string | null;
}

export interface ExportEvent {
  id: string;
  state: "running" | "done" | "failed" | "cancelled";
  progress?: ExportProgress;
  /** Every file made so far. */
  outcomes?: Outcome[];
  error?: string;
  log?: string;
  /** Files of a batch that failed while the rest went on. */
  failures?: FileFailure[];
  copied: boolean;
}

export interface FileFailure {
  name: string;
  message: string;
}

export type JobState = "waiting" | "running" | "done" | "failed" | "cancelled";

/** One export in the queue. */
export interface QueueJob {
  id: string;
  /** First output file name. */
  name: string;
  /** Settings in a few words. */
  summary: string;
  /** Files the job makes. */
  items: number;
  state: JobState;
  outcomes?: Outcome[];
  error?: string;
  failures?: FileFailure[];
  copied: boolean;
}

export interface QueueSnapshot {
  jobs: QueueJob[];
  paused: boolean;
}

/** What a move did: the files that moved, names taken in the folder (those files stay), and failures. */
export interface MoveReport {
  moved: { from: string; to: string }[];
  conflicts: string[];
  failed: { path: string; error: string }[];
}

export interface SavedFrame {
  name: string;
  path: string;
  copied: boolean;
}

export const VIDEO_EXTS = ["mp4", "mkv", "mov", "webm", "avi", "m4v", "ts", "mts", "m2ts", "flv", "wmv", "mpg", "mpeg", "3gp", "ogv"];

export function isVideo(path: string) {
  const ext = path.split(".").pop()?.toLowerCase() ?? "";
  return VIDEO_EXTS.includes(ext);
}

/** One code path for media URLs: the asset protocol or the loopback server. */
export function srcUrl(m: MediaSrc) {
  return m.kind === "asset" ? convertFileSrc(m.value) : m.value;
}

export const fileUrl = (path: string) => convertFileSrc(path);

export type UpdateStatus = { current: string; latest: string; available: boolean; url: string };

export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}

export function baseName(path: string) {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  saveSettings: (settings: Settings) => invoke<AppInfo>("save_settings", { settings }),
  takePendingOpen: () => invoke<string[]>("take_pending_open"),
  checkUpdate: () => invoke<UpdateStatus>("check_update"),
  toolsStatus: () => invoke<ToolsStatus>("tools_status"),
  installFfmpeg: () => invoke<void>("install_ffmpeg"),
  cancelInstall: () => invoke<void>("cancel_install"),
  listFolder: (dir: string, sort: ClipSort, fresh: boolean) => invoke<Listing>("list_folder", { dir, sort, fresh }),
  searchFolder: (dir: string, query: string, sort: ClipSort) => invoke<ClipEntry[]>("search_folder", { dir, query, sort }),
  saveListState: (dir: string, expanded: string[], sort: ClipSort) => invoke<void>("save_list_state", { dir, expanded, sort }),
  clipEntry: (path: string) => invoke<ClipEntry>("clip_entry", { path }),
  openMedia: (path: string) => invoke<OpenInfo>("open_media", { path }),
  probeMedia: (path: string) => invoke<Probe>("probe_media", { path }),
  liveSource: (path: string) => invoke<string>("live_source", { path }),
  filmstrip: (path: string, duration: number, count: number) => invoke<(string | null)[]>("filmstrip", { path, duration, count }),
  planExport: (path: string, options: ExportOptions) => invoke<PlanPreview>("plan_export", { path, options }),
  planSegments: (path: string, ranges: Range[], options: ExportOptions) => invoke<PlanPreview[]>("plan_segments", { path, ranges, options }),
  planJoin: (pieces: Piece[], options: ExportOptions) => invoke<PlanPreview>("plan_join", { pieces, options }),
  missingFiles: (paths: string[]) => invoke<string[]>("missing_files", { paths }),
  startExport: (path: string, options: ExportOptions, name: string, summary: string) => invoke<string>("start_export", { path, options, name, summary }),
  startJoin: (pieces: Piece[], options: ExportOptions, name: string, summary: string) => invoke<string>("start_join", { pieces, options, name, summary }),
  startSegments: (path: string, ranges: Range[], options: ExportOptions, name: string, summary: string) =>
    invoke<string>("start_segments", { path, ranges, options, name, summary }),
  planFiles: (paths: string[], options: FilesOptions) => invoke<PlanPreview[]>("plan_files", { paths, options }),
  startFiles: (paths: string[], options: FilesOptions, summary: string) => invoke<string>("start_files", { paths, options, summary }),
  saveFrame: (path: string, time: number) => invoke<SavedFrame>("save_frame", { path, time }),
  queueList: () => invoke<QueueSnapshot>("queue_list"),
  queueCancel: (id: string) => invoke<void>("queue_cancel", { id }),
  queueRemove: (id: string) => invoke<void>("queue_remove", { id }),
  queueMove: (id: string, dir: -1 | 1) => invoke<void>("queue_move", { id, dir }),
  queueRetry: (id: string) => invoke<void>("queue_retry", { id }),
  queuePause: (paused: boolean) => invoke<void>("queue_pause", { paused }),
  queueClearFinished: () => invoke<void>("queue_clear_finished"),
  requestQuit: () => invoke<void>("request_quit"),
  quitApp: () => invoke<void>("quit_app"),
  copyFile: (path: string) => invoke<void>("copy_file", { path }),
  copyFiles: (paths: string[]) => invoke<void>("copy_files", { paths }),
  reveal: (path: string) => invoke<void>("reveal", { path }),
  openPath: (path: string) => invoke<void>("open_path", { path }),
  trashFile: (path: string) => invoke<void>("trash_file", { path }),
  ensureDir: (path: string) => invoke<void>("ensure_dir", { path }),
  renameFile: (path: string, name: string) => invoke<string>("rename_file", { path, name }),
  moveFiles: (paths: string[], dir: string) => invoke<MoveReport>("move_files", { paths, dir }),
};
