/**
 * The reel: pieces of one or more videos, in play order, that export as one video. It lives in
 * memory only. One piece is selected. Every function is pure and returns the same object when
 * nothing changes.
 */
export interface ReelPiece {
  id: number;
  /** Path of the source video. */
  input: string;
  name: string;
  start: number;
  end: number;
  /** Length of the source video, for picking its filmstrip frame. */
  source: number;
  /** A frame of the piece (a file path), once known. */
  thumb: string | null;
}

export interface Reel {
  list: ReelPiece[];
  selected: number;
  nextId: number;
}

export type NewPiece = Omit<ReelPiece, "id">;

/** Frames in a filmstrip (the same count the player asks for). */
export const STRIP_FRAMES = 48;

/** Crossfade length when the switch is first turned on, in seconds. */
export const DEFAULT_FADE = 0.5;

export const empty = (): Reel => ({ list: [], selected: 0, nextId: 1 });

export const length = (p: { start: number; end: number }): number => p.end - p.start;

/** Append pieces; the last one added is selected. */
export function add(r: Reel, items: NewPiece[]): Reel {
  if (items.length === 0) return r;
  const list = [...r.list, ...items.map((x, i) => ({ ...x, id: r.nextId + i }))];
  return { list, selected: list.length - 1, nextId: r.nextId + items.length };
}

export function select(r: Reel, i: number): Reel {
  if (i < 0 || i >= r.list.length || i === r.selected) return r;
  return { ...r, selected: i };
}

/** The previous (-1) or next (1) piece; stays put at either end. */
export const step = (r: Reel, dir: -1 | 1): Reel => select(r, Math.min(r.list.length - 1, Math.max(0, r.selected + dir)));

/** Remove piece `i` (the selected one by default); the selection stays on the same place in the list. */
export function remove(r: Reel, i = r.selected): Reel {
  if (i < 0 || i >= r.list.length) return r;
  const list = r.list.filter((_, k) => k !== i);
  const selected = i < r.selected ? r.selected - 1 : Math.min(r.selected, Math.max(0, list.length - 1));
  return { ...r, list, selected };
}

/** Move piece `from` to position `to`. The selection stays on the same piece. */
export function move(r: Reel, from: number, to: number): Reel {
  const n = r.list.length;
  if (from === to || from < 0 || to < 0 || from >= n || to >= n) return r;
  const list = r.list.slice();
  const [x] = list.splice(from, 1);
  list.splice(to, 0, x);
  const was = r.list[r.selected]?.id;
  return { ...r, list, selected: Math.max(0, list.findIndex((p) => p.id === was)) };
}

/** Move the selected piece one place earlier (-1) or later (1). */
export const shift = (r: Reel, dir: -1 | 1): Reel => move(r, r.selected, r.selected + dir);

/** Give piece `i` (the selected one by default) a new range. */
export function update(r: Reel, range: { start: number; end: number }, i = r.selected): Reel {
  const p = r.list[i];
  if (!p || (p.start === range.start && p.end === range.end)) return r;
  return { ...r, list: r.list.map((x, k) => (k === i ? { ...x, start: range.start, end: range.end, thumb: null } : x)) };
}

export function setThumb(r: Reel, id: number, thumb: string): Reel {
  const i = r.list.findIndex((p) => p.id === id);
  if (i < 0 || r.list[i].thumb === thumb) return r;
  return { ...r, list: r.list.map((x, k) => (k === i ? { ...x, thumb } : x)) };
}

export const clear = (r: Reel): Reel => (r.list.length === 0 ? r : { ...r, list: [], selected: 0 });

/** Which filmstrip frame shows piece `p`: the one at its middle. */
export function thumbIndex(p: ReelPiece, count = STRIP_FRAMES): number {
  if (p.source <= 0) return 0;
  return Math.min(count - 1, Math.max(0, Math.floor(((p.start + p.end) / 2 / p.source) * count)));
}

/** Total length of the exported video; each crossfade overlaps two neighbours by `fade` seconds. */
export function total(r: Reel, fade = 0): number {
  const sum = r.list.reduce((n, p) => n + length(p), 0);
  return Math.max(0, sum - Math.max(0, r.list.length - 1) * fade);
}

/** The first piece too short for a crossfade of `fade` seconds (it must last at least twice that), or null. */
export function tooShort(r: Reel, fade: number): { index: number; piece: ReelPiece } | null {
  if (fade <= 0 || r.list.length < 2) return null;
  const index = r.list.findIndex((p) => length(p) < 2 * fade - 1e-9);
  return index < 0 ? null : { index, piece: r.list[index] };
}
