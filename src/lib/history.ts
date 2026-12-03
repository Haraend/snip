/**
 * Undo and redo: one list of steps, each holding the value of one slice of state before and after.
 * A step is scoped to a video (its segments) or global (`scope` null: the reel, the crop frame).
 * Undo takes the newest step that is global or belongs to the open video; redo mirrors it. Every
 * function is pure and returns the same object when nothing changes. Memory only.
 */

/** Most steps kept; the oldest go first. */
export const MAX_STEPS = 100;
/** Repeated nudges of one kind on one target within this many ms are one step. */
export const MERGE_MS = 600;

export interface Edit {
  /** The video's path, or null for a change that holds for every video. */
  scope: string | null;
  /** Which part of the state the values belong to. */
  slice: string;
  /** What kind of change; with `target` it decides what merges. */
  kind: string;
  target: number | null;
  /** Names the change in the toast: `Undo: ${label}`. */
  label: string;
  /** Whether a quick repeat of this edit joins the last step. */
  merge: boolean;
  before: unknown;
  after: unknown;
  /** Time of the edit, in ms. */
  at: number;
}

export interface Step extends Edit {
  seq: number;
}

export interface History {
  /** Oldest first, in order of `seq`. */
  undo: Step[];
  /** In the order they were undone; the last is the next to redo. */
  redo: Step[];
  seq: number;
}

export const empty = (): History => ({ undo: [], redo: [], seq: 0 });

const same = (a: unknown, b: unknown): boolean => JSON.stringify(a) === JSON.stringify(b);

/** Add an edit. A change that leaves the value as it was is dropped; an edit drops the redo steps of its own scope. */
export function record(h: History, e: Edit): History {
  if (same(e.before, e.after)) return h;
  const redo = h.redo.some((s) => s.scope === e.scope) ? h.redo.filter((s) => s.scope !== e.scope) : h.redo;
  const last = h.undo[h.undo.length - 1];
  if (e.merge && last?.merge && last.scope === e.scope && last.slice === e.slice && last.kind === e.kind && last.target === e.target && e.at - last.at <= MERGE_MS) {
    const undo = h.undo.slice(0, -1);
    if (!same(last.before, e.after)) undo.push({ ...last, after: e.after, at: e.at });
    return { ...h, undo, redo };
  }
  const seq = h.seq + 1;
  const undo = [...h.undo, { ...e, seq }];
  return { undo: undo.length > MAX_STEPS ? undo.slice(undo.length - MAX_STEPS) : undo, redo, seq };
}

/** The index of the last step that applies with `open` (a video's path, or null when none is open). */
const last = (list: Step[], open: string | null): number => {
  for (let i = list.length - 1; i >= 0; i--) if (list[i].scope === null || list[i].scope === open) return i;
  return -1;
};

export const canUndo = (h: History, open: string | null): boolean => last(h.undo, open) >= 0;
export const canRedo = (h: History, open: string | null): boolean => last(h.redo, open) >= 0;

export interface Moved {
  history: History;
  step: Step;
}

/** Take the step to undo; apply its `before`. */
export function undo(h: History, open: string | null): Moved | null {
  const i = last(h.undo, open);
  if (i < 0) return null;
  const step = h.undo[i];
  return { step, history: { ...h, undo: h.undo.filter((_, k) => k !== i), redo: [...h.redo, step] } };
}

/** Take the step to redo; apply its `after`. */
export function redo(h: History, open: string | null): Moved | null {
  const i = last(h.redo, open);
  if (i < 0) return null;
  const step = h.redo[i];
  const at = h.undo.findIndex((s) => s.seq > step.seq);
  const undo = h.undo.slice();
  undo.splice(at < 0 ? undo.length : at, 0, step);
  return { step, history: { ...h, undo, redo: h.redo.filter((_, k) => k !== i) } };
}
