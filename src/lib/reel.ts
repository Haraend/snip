/**
 * The reel: videos, in play order, that export as one video. A reel item is a video, not a range:
 * it exports that video's segments as they are at export time (`flatten`). It lives in memory
 * only. One video is selected. Every function is pure and returns the same object when nothing
 * changes.
 */
import type { Segments } from "./segments.ts";

export interface ReelVideo {
  id: number;
  /** Path of the source video. */
  input: string;
  name: string;
  /** Length of the source video, for picking its filmstrip frame and for a whole-video fallback. */
  source: number;
  /** A frame of the video (a file path), once known. */
  thumb: string | null;
}

export interface Reel {
  list: ReelVideo[];
  selected: number;
  nextId: number;
}

export type NewVideo = Omit<ReelVideo, "id">;

/** One range of the export: a segment of a reel video. */
export interface Piece {
  input: string;
  name: string;
  start: number;
  end: number;
  /** Position of the video in the reel, and of the segment in the video (0-based), and how many it has. */
  video: number;
  segment: number;
  count: number;
}

/** Frames in a filmstrip (the same count the player asks for). */
export const STRIP_FRAMES = 48;

/** Crossfade length when the switch is first turned on, in seconds. */
export const DEFAULT_FADE = 0.5;

export const empty = (): Reel => ({ list: [], selected: 0, nextId: 1 });

export const length = (p: { start: number; end: number }): number => p.end - p.start;

export const indexOf = (r: Reel, input: string): number => r.list.findIndex((x) => x.input === input);

/** Append a video and select it; a video already in the reel is only selected. */
export function add(r: Reel, item: NewVideo): Reel {
  const at = indexOf(r, item.input);
  if (at >= 0) return select(r, at);
  return { list: [...r.list, { ...item, id: r.nextId }], selected: r.list.length, nextId: r.nextId + 1 };
}

/** Add the video, or remove it when it is already in the reel. */
export const toggle = (r: Reel, item: NewVideo): Reel => {
  const at = indexOf(r, item.input);
  return at >= 0 ? remove(r, at) : add(r, item);
};

export function select(r: Reel, i: number): Reel {
  if (i < 0 || i >= r.list.length || i === r.selected) return r;
  return { ...r, selected: i };
}

/** The previous (-1) or next (1) video; stays put at either end. */
export const step = (r: Reel, dir: -1 | 1): Reel => select(r, Math.min(r.list.length - 1, Math.max(0, r.selected + dir)));

/** Remove video `i` (the selected one by default); the selection stays on the same place in the list. */
export function remove(r: Reel, i = r.selected): Reel {
  if (i < 0 || i >= r.list.length) return r;
  const list = r.list.filter((_, k) => k !== i);
  const selected = i < r.selected ? r.selected - 1 : Math.min(r.selected, Math.max(0, list.length - 1));
  return { ...r, list, selected };
}

/** Move video `from` to position `to`. The selection stays on the same video. */
export function move(r: Reel, from: number, to: number): Reel {
  const n = r.list.length;
  if (from === to || from < 0 || to < 0 || from >= n || to >= n) return r;
  const list = r.list.slice();
  const [x] = list.splice(from, 1);
  list.splice(to, 0, x);
  const was = r.list[r.selected]?.id;
  return { ...r, list, selected: Math.max(0, list.findIndex((p) => p.id === was)) };
}

/** Move the selected video one place earlier (-1) or later (1). */
export const shift = (r: Reel, dir: -1 | 1): Reel => move(r, r.selected, r.selected + dir);

export function setThumb(r: Reel, id: number, thumb: string): Reel {
  const i = r.list.findIndex((p) => p.id === id);
  if (i < 0 || r.list[i].thumb === thumb) return r;
  return { ...r, list: r.list.map((x, k) => (k === i ? { ...x, thumb } : x)) };
}

export const clear = (r: Reel): Reel => (r.list.length === 0 ? r : { ...r, list: [], selected: 0 });

/** Which filmstrip frame shows a video: the one at its middle. */
export const thumbIndex = (count = STRIP_FRAMES): number => Math.floor(count / 2);

/** The segments of each reel video, in reel order, as the pieces the export joins. A video without known segments exports whole. */
export function flatten(r: Reel, segmentsOf: (input: string) => Segments | undefined): Piece[] {
  return r.list.flatMap((v, video) => {
    const list = segmentsOf(v.input)?.list ?? [{ start: 0, end: v.source }];
    return list.map((s, segment) => ({ input: v.input, name: v.name, start: s.start, end: s.end, video, segment, count: list.length }));
  });
}

/** Total length of the exported video; each crossfade overlaps two neighbours by `fade` seconds. */
export function total(pieces: Piece[], fade = 0): number {
  const sum = pieces.reduce((n, p) => n + length(p), 0);
  return Math.max(0, sum - Math.max(0, pieces.length - 1) * fade);
}

/** The first piece too short for a crossfade of `fade` seconds (it must last at least twice that), or null. */
export function tooShort(pieces: Piece[], fade: number): { index: number; piece: Piece } | null {
  if (fade <= 0 || pieces.length < 2) return null;
  const index = pieces.findIndex((p) => length(p) < 2 * fade - 1e-9);
  return index < 0 ? null : { index, piece: pieces[index] };
}
