/**
 * The virtual timeline. The app works in source time (seconds from the start of the file, the
 * same time exports use). The `<video>` element reports its own time:
 *  - direct: the file itself, `currentTime = source time + origin` (origin is 0 unless the
 *    webview keeps a non-zero start time of the file);
 *  - live: an ffmpeg stream that began at `streamStart`, so `currentTime = source time - streamStart`.
 */

export type Mode = "direct" | "live";

export interface Clock {
  mode: Mode;
  origin: number;
  streamStart: number;
}

export type PlayerStatus = { kind: "idle" } | { kind: "loading" } | { kind: "ready" } | { kind: "error"; message: string };

/** Nothing usable from a direct source after this long: try the next one. */
export const DIRECT_TIMEOUT_MS = 3000;
/** The live stream should start in about a second; give it room on a busy machine. */
export const LIVE_TIMEOUT_MS = 10000;
/** While dragging, the live stream is restarted only after the pointer rests this long. */
export const LIVE_DEBOUNCE_MS = 200;
/** A seek this close to the end of what is buffered still waits for data: reload instead. */
const EDGE = 0.25;

export const toSource = (c: Clock, videoTime: number) => (c.mode === "live" ? c.streamStart + videoTime : videoTime - c.origin);
export const toVideo = (c: Clock, sourceTime: number) => (c.mode === "live" ? sourceTime - c.streamStart : sourceTime + c.origin);

export interface Range {
  start: number;
  end: number;
}

/** Whether video time `t` can be shown without loading more. */
export function isBuffered(ranges: Range[], t: number): boolean {
  return t >= 0 && ranges.some((r) => t >= r.start && t <= r.end - EDGE);
}

/** What a seek to source time `t` needs. Direct playback always seeks the element itself. */
export function seekAction(c: Clock, t: number, ranges: Range[]): "seek" | "reload" {
  if (c.mode === "direct") return "seek";
  return isBuffered(ranges, toVideo(c, t)) ? "seek" : "reload";
}

/** The element's start time when it keeps the file's own start (seekable range begins there). */
export function originOf(seekable: Range[]): number {
  const s = seekable[0]?.start ?? 0;
  return Number.isFinite(s) && s > 0 ? s : 0;
}

/** Duration in source time from the element's. */
export function directDuration(videoDuration: number, origin: number): number {
  return Number.isFinite(videoDuration) && videoDuration - origin > 0 ? videoDuration - origin : 0;
}

/** "720p": the shorter side of the live stream. */
export function liveHeight(video: { width: number; height: number } | null): number {
  return video ? Math.min(video.width, video.height, 720) : 720;
}

export function rangesOf(r: TimeRanges): Range[] {
  return Array.from({ length: r.length }, (_, i) => ({ start: r.start(i), end: r.end(i) }));
}
