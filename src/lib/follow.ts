/**
 * Everything that remembers a clip by its path follows it when the file is renamed or moved:
 * the open video, the segments kept per video, the reel, the selection, the undo history, the
 * list. `Moves` maps each old path to its new one. Every function is pure and returns the same
 * object when nothing it holds was moved.
 */
import type { ClipEntry } from "./api.ts";
import { fileName } from "./names.ts";
import type { History } from "./history.ts";
import type { Reel } from "./reel.ts";
import type { Selection } from "./selection.ts";
import type { Segments } from "./segments.ts";

export type Moves = ReadonlyMap<string, string>;

export const follow = (m: Moves, path: string): string => m.get(path) ?? path;
const touches = (m: Moves, paths: Iterable<string>) => [...paths].some((p) => m.has(p));

export function followSegments(mem: Record<string, Segments>, m: Moves): Record<string, Segments> {
  if (!touches(m, Object.keys(mem))) return mem;
  return Object.fromEntries(Object.entries(mem).map(([p, s]) => [follow(m, p), s]));
}

export function followReel(r: Reel, m: Moves): Reel {
  if (!touches(m, r.list.map((v) => v.input))) return r;
  return { ...r, list: r.list.map((v) => (m.has(v.input) ? { ...v, input: follow(m, v.input), name: fileName(follow(m, v.input)) } : v)) };
}

export function followSelection(s: Selection, m: Moves): Selection {
  if (!touches(m, s.items.keys()) && !(s.anchor && m.has(s.anchor))) return s;
  return { items: new Map([...s.items].map(([p, size]) => [follow(m, p), size])), anchor: s.anchor === null ? null : follow(m, s.anchor) };
}

/** Steps scoped to a moved video, and the reels saved inside steps, point at the new path. */
export function followHistory(h: History, m: Moves): History {
  const one = (s: History["undo"][number]) => {
    const scope = s.scope === null ? null : follow(m, s.scope);
    const reel = s.slice === "reel";
    const before = reel ? followReel(s.before as Reel, m) : s.before;
    const after = reel ? followReel(s.after as Reel, m) : s.after;
    return scope === s.scope && before === s.before && after === s.after ? s : { ...s, scope, before, after };
  };
  const undo = h.undo.map(one);
  const redo = h.redo.map(one);
  return undo.every((s, i) => s === h.undo[i]) && redo.every((s, i) => s === h.redo[i]) ? h : { ...h, undo, redo };
}

/** The clip of the list under its new path and name (what the list shows until it is read again). */
export const followEntry = (e: ClipEntry, m: Moves): ClipEntry => (m.has(e.path) ? { ...e, path: follow(m, e.path), name: fileName(follow(m, e.path)) } : e);
