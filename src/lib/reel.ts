/**
 * The reel: videos, in play order, that export as one video. A reel item is a video, not a range:
 * it exports that video's segments as they are at export time (`flatten`). It lives in memory
 * only. One video is selected. Every function is pure and returns the same object when nothing
 * changes.
 */
import type { Piece as WirePiece, Transition, TransitionStyle } from "./api.ts";
import { type Segment, type Segments, speedOf, volumeOf } from "./segments.ts";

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
  /** Speed and volume of the segment (1 when absent). */
  speed?: number;
  volume?: number;
  /** Position of the video in the reel, and of the segment in the video (0-based), and how many it has. */
  video: number;
  segment: number;
  count: number;
}

/** Frames in a filmstrip (the same count the player asks for). */
export const STRIP_FRAMES = 48;

export const empty = (): Reel => ({ list: [], selected: 0, nextId: 1 });

/** Length of a piece in the output (its range, sped up or slowed down). */
export const length = (p: { start: number; end: number; speed?: number }): number => (p.end - p.start) / (p.speed ?? 1);

export const indexOf = (r: Reel, input: string): number => r.list.findIndex((x) => x.input === input);

/** Append a video and select it; a video already in the reel is only selected. */
export function add(r: Reel, item: NewVideo): Reel {
  const at = indexOf(r, item.input);
  if (at >= 0) return select(r, at);
  return { list: [...r.list, { ...item, id: r.nextId }], selected: r.list.length, nextId: r.nextId + 1 };
}

/** Append the videos that are not in the reel yet, in order; the selection stays where it was. */
export function addMissing(r: Reel, items: NewVideo[]): Reel {
  let next = r;
  for (const item of items) {
    if (indexOf(next, item.input) >= 0) continue;
    next = { ...next, list: [...next.list, { ...item, id: next.nextId }], nextId: next.nextId + 1 };
  }
  return next;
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
    const list: Segment[] = segmentsOf(v.input)?.list ?? [{ start: 0, end: v.source }];
    return list.map((s, segment) => ({
      input: v.input,
      name: v.name,
      start: s.start,
      end: s.end,
      ...(speedOf(s) !== 1 ? { speed: speedOf(s) } : {}),
      ...(volumeOf(s) !== 1 ? { volume: volumeOf(s) } : {}),
      video,
      segment,
      count: list.length,
    }));
  });
}

/** The wire form of the pieces: what a join sends. */
export const toPieces = (pieces: Piece[]): WirePiece[] =>
  pieces.map((p) => ({ input: p.input, start: p.start, end: p.end, ...(p.speed ? { speed: p.speed } : {}), ...(p.volume !== undefined ? { volume: p.volume } : {}) }));

/** Styles that overlap the two neighbours by their length. Cut and glitch join them end to end. */
export const OVERLAPS: Record<TransitionStyle, boolean> = { cut: false, crossfade: true, black: true, flash: true, whip: true, zoom: true, glitch: false };

/** Whether the transition applies between piece `i` and the next one. */
export function joinsAt(pieces: Piece[], i: number, t: Pick<Transition, "style" | "scope">): boolean {
  if (t.style === "cut" || i < 0 || i >= pieces.length - 1) return false;
  return t.scope === "all" || pieces[i].video !== pieces[i + 1].video;
}

/** Estimated length of the exported video: the pieces in a row, less each overlap. The backend's plan has the exact figure. */
export function total(pieces: Piece[], t?: Transition): number {
  const sum = pieces.reduce((n, p) => n + length(p), 0);
  if (!t || !OVERLAPS[t.style] || t.seconds <= 0) return sum;
  let overlaps = 0;
  for (let i = 0; i < pieces.length - 1; i++) if (joinsAt(pieces, i, t)) overlaps++;
  return Math.max(0, sum - overlaps * t.seconds);
}

/** A backend message that starts "Piece N" (1-based), with N turned into the piece's video and segment. */
export function explainPiece(message: string, pieces: Piece[], single = false): string {
  const m = /^Piece (\d+)\b/.exec(message);
  if (!m) return message;
  const p = pieces[Number(m[1]) - 1];
  if (!p) return message;
  const who = single ? `Segment ${p.segment + 1}` : `${p.name}${p.count > 1 ? ` segment ${p.segment + 1}` : ""}`;
  return who + message.slice(m[0].length);
}
