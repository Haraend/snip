import type { ExportSettings, PlanPreview } from "./api.ts";
import { formatMB } from "./time.ts";

/** Selected clips (path -> size, so the total survives folders being collapsed) and the row a range starts from. */
export interface Selection {
  items: ReadonlyMap<string, number>;
  anchor: string | null;
}

export type Pickable = { path: string; size: number };

export const NONE: Selection = { items: new Map(), anchor: null };

export const count = (s: Selection) => s.items.size;
export const totalSize = (s: Selection) => [...s.items.values()].reduce((a, b) => a + b, 0);
export const paths = (s: Selection) => [...s.items.keys()];

/** Ctrl/Cmd+click and X: flip one clip. It becomes the anchor. */
export function toggle(s: Selection, c: Pickable): Selection {
  const items = new Map(s.items);
  if (!items.delete(c.path)) items.set(c.path, c.size);
  return { items, anchor: c.path };
}

/** Shift+click: add every visible clip between the anchor and `to`. Without an anchor it is `to` alone. The anchor stays. */
export function range(s: Selection, visible: readonly Pickable[], to: string): Selection {
  const b = visible.findIndex((c) => c.path === to);
  if (b < 0) return s;
  const a = s.anchor === null ? b : visible.findIndex((c) => c.path === s.anchor);
  const [lo, hi] = a < 0 ? [b, b] : [Math.min(a, b), Math.max(a, b)];
  const items = new Map(s.items);
  for (const c of visible.slice(lo, hi + 1)) items.set(c.path, c.size);
  return { items, anchor: s.anchor !== null && a >= 0 ? s.anchor : to };
}

/** Ctrl+A: every visible clip, added to what is selected. */
export function selectAll(s: Selection, visible: readonly Pickable[]): Selection {
  const items = new Map(s.items);
  for (const c of visible) items.set(c.path, c.size);
  return { items, anchor: s.anchor };
}

/** A plain click opens the clip and leaves the selection alone; it only moves the anchor. */
export const anchorAt = (s: Selection, path: string): Selection => (s.anchor === path ? s : { ...s, anchor: path });

export const clear = (): Selection => NONE;

/** What the list bar says about a batch: the files and what each will be, as data. */
export function batchSummary(n: number, goal: ExportSettings["goal"], previews: PlanPreview[] | null): string {
  const files = `${n} ${n === 1 ? "file" : "files"}`;
  const bad = previews ? previews.filter((p) => p.error).length : 0;
  const each =
    goal.kind === "size"
      ? `under ${goal.mb} MB each`
      : goal.kind === "copy"
        ? "stream copy"
        : previews && previews.length === n && previews.every((p) => p.summary?.estimatedBytes != null)
          ? `≈ ${formatMB(previews.reduce((a, p) => a + (p.summary?.estimatedBytes ?? 0), 0))} in all`
          : null;
  return [files, each, bad > 0 ? `${bad} failing` : null].filter(Boolean).join(" · ");
}

/** The selection without these paths (trashed clips). */
export function without(s: Selection, gone: readonly string[]): Selection {
  if (!gone.some((p) => s.items.has(p))) return s;
  const items = new Map(s.items);
  for (const p of gone) items.delete(p);
  return { items, anchor: s.anchor !== null && gone.includes(s.anchor) ? null : s.anchor };
}
