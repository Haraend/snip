/**
 * What the clip menu offers, as data: one list for a single clip, one for several. Groups are
 * separated by a line and carry no headings. An item that cannot act has `why`.
 */
import { fileName } from "./names.ts";
import { formatMB } from "./time.ts";
import { queueWhy, reelAddWhy, trashWhy } from "./reasons.ts";

export type ItemId = "open" | "player" | "reel" | "queue" | "rename" | "copyFile" | "copyPath" | "reveal" | "move" | "trash";

export interface MenuItem {
  id: ItemId;
  label: string;
  /** Keys of the shortcut; "Mod" is Ctrl, or Cmd on a Mac. */
  keys?: string[];
  danger?: boolean;
  why?: string | null;
}

export interface ClipMenu {
  /** Quiet data line above several clips, else null. */
  header: string | null;
  groups: MenuItem[][];
}

export interface Target {
  path: string;
  size: number;
}

export interface MenuContext {
  canTrash: boolean;
  /** ffmpeg is found. */
  ready: boolean;
  inReel: (path: string) => boolean;
}

/** Keys of each item, as the menu, the list and the shortcuts dialog share them. */
export const KEYS: Record<ItemId, string[]> = {
  open: ["Enter"],
  player: ["Mod", "Enter"],
  reel: ["Shift", "R"],
  queue: ["Mod", "Shift", "B"],
  rename: ["F2"],
  copyFile: ["Mod", "C"],
  copyPath: ["Mod", "Alt", "C"],
  reveal: ["Mod", "Shift", "Enter"],
  move: ["Mod", "Shift", "M"],
  trash: ["Delete"],
};

const noun = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

export function clipMenu(targets: readonly Target[], ctx: MenuContext): ClipMenu {
  const n = targets.length;
  const many = n > 1;
  const item = (id: ItemId, label: string, extra: Partial<MenuItem> = {}): MenuItem => ({ id, label, keys: KEYS[id], ...extra });
  const reel = item("reel", "Add to reel", { why: reelAddWhy(targets.filter((t) => ctx.inReel(t.path)).length, n) });
  const queue = item("queue", "Add to queue", { why: queueWhy(ctx.ready) });
  const move = item("move", "Move to folder…");
  const trash = item("trash", "Move to trash", { danger: true, why: trashWhy(ctx.canTrash) });
  if (many) {
    return {
      header: `${noun(n, "clip", "clips")} · ${formatMB(targets.reduce((a, t) => a + t.size, 0))}`,
      groups: [[reel, queue], [item("copyFile", "Copy files"), item("copyPath", "Copy paths"), move], [trash]],
    };
  }
  return {
    header: null,
    groups: [
      [item("open", "Open"), item("player", "Open in default player")],
      [reel, queue],
      [item("rename", "Rename"), item("copyFile", "Copy file"), item("copyPath", "Copy path"), item("reveal", "Show in folder"), move],
      [trash],
    ],
  };
}

/** The question before several clips go to the trash. */
export const trashQuestion = (n: number): string => `Move ${noun(n, "clip", "clips")} to the trash?`;

/** The toast after a move: what went, and what stayed because the name was taken. */
export function moveResult(moved: number, conflicts: number, failed: number, folder: string): { text: string; ok: boolean } {
  const parts = [
    moved > 0 ? `Moved ${noun(moved, "clip", "clips")} to ${folder}` : null,
    conflicts > 0 ? `${noun(conflicts, "name", "names")} already in ${folder}` : null,
    failed > 0 ? `${failed} failed` : null,
  ].filter(Boolean);
  return { text: parts.join(" · ") || "Nothing to move", ok: moved > 0 && conflicts === 0 && failed === 0 };
}

export interface Destination {
  path: string;
  name: string;
  depth: number;
}

/** Folders a clip can be moved to: the places (pinned folders, exports) and the subfolders the list has read. */
export function destinations(places: readonly string[], nodes: Record<string, { folders: { path: string; name: string }[] }>): Destination[] {
  const out: Destination[] = [];
  const seen = new Set<string>();
  const walk = (path: string, name: string, depth: number) => {
    if (seen.has(path)) return;
    seen.add(path);
    out.push({ path, name, depth });
    for (const f of nodes[path]?.folders ?? []) walk(f.path, f.name, depth + 1);
  };
  for (const p of places) walk(p, fileName(p), 0);
  return out;
}
