/**
 * Segments: ranges of the open video, in time order, never overlapping. There is always at
 * least one and exactly one is active (the one the in/out keys and the handles edit).
 * Every function is pure and returns the same object when nothing changes.
 */
import type { PlanPreview } from "./api.ts";
import { formatMB } from "./time.ts";

export interface Segment {
  start: number;
  end: number;
}

export interface Segments {
  list: Segment[];
  active: number;
}

/** Shortest segment, in seconds. */
export const MIN_SEG = 0.1;

export const full = (duration: number): Segments => ({ list: [{ start: 0, end: Math.max(0, duration) }], active: 0 });

export const activeOf = (s: Segments): Segment => s.list[s.active] ?? s.list[0];

/** The room segment `i` has: the end of the one before it to the start of the one after it. */
function room(s: Segments, i: number, duration: number): { lo: number; hi: number } {
  return { lo: s.list[i - 1]?.end ?? 0, hi: s.list[i + 1]?.start ?? duration };
}

function replace(s: Segments, seg: Segment): Segments {
  const cur = activeOf(s);
  if (cur.start === seg.start && cur.end === seg.end) return s;
  return { ...s, list: s.list.map((x, i) => (i === s.active ? seg : x)) };
}

/** Set the active segment's in point at `t`. Past its end, the segment runs on to the next one. */
export function setIn(s: Segments, t: number, duration: number): Segments {
  const a = activeOf(s);
  const { lo, hi } = room(s, s.active, duration);
  if (t > hi - MIN_SEG) return s;
  const start = Math.max(t, lo);
  return replace(s, { start, end: start < a.end - MIN_SEG ? a.end : hi });
}

/** Set the active segment's out point at `t`. Before its start, the segment starts after the previous one. */
export function setOut(s: Segments, t: number, duration: number): Segments {
  const a = activeOf(s);
  const { lo, hi } = room(s, s.active, duration);
  if (t < lo + MIN_SEG) return s;
  const end = Math.min(t, hi);
  return replace(s, end > a.start + MIN_SEG ? { start: a.start, end } : { start: lo, end });
}

/** Drag a handle of the active segment: it stops at its neighbours and keeps the minimum length. */
export function resize(s: Segments, edge: "in" | "out", t: number, duration: number): Segments {
  const a = activeOf(s);
  const { lo, hi } = room(s, s.active, duration);
  if (edge === "in") return replace(s, { start: Math.max(lo, Math.min(t, a.end - MIN_SEG)), end: a.end });
  return replace(s, { start: a.start, end: Math.min(hi, Math.max(t, a.start + MIN_SEG)) });
}

/** Move segment `i` by `delta` seconds, keeping its length. It stops at the video's ends and at its neighbours. */
export function move(s: Segments, i: number, delta: number, duration: number): Segments {
  const x = s.list[i];
  if (!x || !Number.isFinite(delta)) return s;
  const { lo, hi } = room(s, i, duration);
  const len = x.end - x.start;
  const start = Math.min(Math.max(x.start + delta, lo), Math.max(lo, hi - len));
  const end = start + len > hi ? hi : start + len;
  if (start === x.start && end === x.end) return s;
  return { ...s, list: s.list.map((y, k) => (k === i ? { start, end } : y)) };
}

/**
 * Give segment `i` the length `seconds`, keeping its start. If that runs past the next segment
 * (or the end of the video) the start moves back as far as needed; if it still cannot fit, the
 * longest length that fits is used.
 */
export function setLength(s: Segments, i: number, seconds: number, duration: number): Segments {
  const x = s.list[i];
  if (!x || !Number.isFinite(seconds)) return s;
  const { lo, hi } = room(s, i, duration);
  const len = Math.min(Math.max(seconds, MIN_SEG), Math.max(0, hi - lo));
  const start = Math.max(lo, Math.min(x.start, hi - len));
  const end = start + len > hi ? hi : start + len;
  if (start === x.start && end === x.end) return s;
  return { ...s, list: s.list.map((y, k) => (k === i ? { start, end } : y)) };
}

/** "10", "10.5", "1:30", "1:02:03.5" to seconds; null when it is not a positive time. */
export function parseLength(text: string): number | null {
  const parts = text.trim().replace(",", ".").split(":");
  if (parts.length > 3 || parts.some((p) => !/^(\d+(\.\d*)?|\.\d+)$/.test(p))) return null;
  const secs = parts.reduce((total, p) => total * 60 + Number(p), 0);
  return secs > 0 ? secs : null;
}

/**
 * A new segment from `t` to the next segment's start (or the end), which becomes active. Inside
 * a segment it splits that one at `t`. Null when there is no room for it.
 */
export function add(s: Segments, t: number, duration: number): Segments | null {
  const inside = s.list.findIndex((x) => x.start <= t && t < x.end);
  if (inside >= 0) {
    const x = s.list[inside];
    if (t - x.start < MIN_SEG || x.end - t < MIN_SEG) return null;
    const list = [...s.list.slice(0, inside), { start: x.start, end: t }, { start: t, end: x.end }, ...s.list.slice(inside + 1)];
    return { list, active: inside + 1 };
  }
  const at = s.list.findIndex((x) => x.start > t);
  const index = at < 0 ? s.list.length : at;
  const end = s.list[index]?.start ?? duration;
  if (t < 0 || end - t < MIN_SEG) return null;
  const list = [...s.list.slice(0, index), { start: t, end }, ...s.list.slice(index)];
  return { list, active: index };
}

/** Remove segment `i` (the active one by default). The last one is never removed. */
export function remove(s: Segments, i = s.active): Segments {
  if (s.list.length < 2 || i < 0 || i >= s.list.length) return s;
  const list = s.list.filter((_, k) => k !== i);
  const active = i < s.active ? s.active - 1 : i === s.active ? Math.min(i, list.length - 1) : s.active;
  return { list, active };
}

export function activate(s: Segments, i: number): Segments {
  if (i < 0 || i >= s.list.length || i === s.active) return s;
  return { ...s, active: i };
}

/** The previous (-1) or next (1) segment; stays put at either end. */
export const step = (s: Segments, dir: -1 | 1): Segments => activate(s, Math.min(s.list.length - 1, Math.max(0, s.active + dir)));

/** The segment containing `t`, or -1. */
export const hit = (s: Segments, t: number): number => s.list.findIndex((x) => t >= x.start && t <= x.end);

/**
 * The video turned out to last `duration` (it was `was`): segments ending at the old end follow
 * it, the rest are clamped, and ones that vanish are dropped (one always remains).
 */
export function fit(s: Segments, duration: number, was: number): Segments {
  const list = s.list.map((x) => ({
    start: Math.min(x.start, duration),
    end: Math.abs(x.end - was) < 0.01 || x.end > duration ? duration : x.end,
  }));
  const kept = list.filter((x) => x.end - x.start >= MIN_SEG);
  if (kept.length === 0) return full(duration);
  const same = kept.length === s.list.length && kept.every((x, i) => x.start === s.list[i].start && x.end === s.list[i].end);
  if (same) return s;
  const active = kept.indexOf(list[s.active] ?? kept[0]);
  return { list: kept, active: active < 0 ? 0 : active };
}

// ---------- export previews ----------

/** One preview for a job of several files: the largest file's summary, every file's command, the first error. */
export function combinePreviews(list: PlanPreview[]): PlanPreview {
  const failed = list.findIndex((p) => p.error);
  if (failed >= 0) return { summary: null, ext: null, command: null, error: list.length > 1 ? `File ${failed + 1}: ${list[failed].error}` : list[failed].error };
  const biggest = list.reduce((a, b) => ((b.summary?.estimatedBytes ?? 0) > (a.summary?.estimatedBytes ?? 0) ? b : a), list[0]);
  const summary = biggest.summary ? { ...biggest.summary, copyFits: list.every((p) => p.summary?.copyFits) } : null;
  return { summary, ext: list[0].ext, command: list.map((p) => p.command).filter(Boolean).join("\n"), error: null };
}

/** Per-file size estimates: every file when there are few, else the count and the largest. */
export function batchEstimate(list: PlanPreview[]): string | null {
  const sizes = list.map((p) => p.summary?.estimatedBytes);
  if (sizes.some((b) => b == null)) return null;
  const bytes = sizes as number[];
  if (bytes.length <= 3) {
    const sizes = bytes.map(formatMB);
    const unit = sizes.every((x) => x.endsWith(" MB")) ? " MB" : "";
    return `${bytes.length} files · ≈ ${sizes.map((x) => (unit ? x.slice(0, -3) : x)).join(" / ")}${unit}`;
  }
  return `${bytes.length} files · up to ≈ ${formatMB(Math.max(...bytes))}`;
}
