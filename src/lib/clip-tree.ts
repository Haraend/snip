import type { ClipEntry, ClipSort, FolderEntry } from "@/lib/api";

/** What one folder holds, as listed. An unreadable folder is `ready` and empty. */
export interface TreeNode {
  folders: FolderEntry[];
  clips: ClipEntry[];
  status: "loading" | "ready";
}

export type Row =
  | { kind: "folder"; key: string; folder: FolderEntry; depth: number; open: boolean; loading: boolean; parent: string }
  | { kind: "clip"; key: string; entry: ClipEntry; depth: number; parent: string }
  | { kind: "note"; key: string; text: string; depth: number };

export const FOLDER_H = 32;
export const CLIP_H = 48;

export const rowHeight = (r: Row) => (r.kind === "clip" ? CLIP_H : FOLDER_H);

/** The visible tree as one flat list: folders first, then clips, children right under their folder. */
export function flatten(root: string, nodes: Record<string, TreeNode>, expanded: ReadonlySet<string>): Row[] {
  const rows: Row[] = [];
  const walk = (dir: string, depth: number) => {
    const node = nodes[dir];
    if (!node) return;
    for (const folder of node.folders) {
      const open = expanded.has(folder.path);
      const child = nodes[folder.path];
      rows.push({ kind: "folder", key: folder.path, folder, depth, open, loading: open && (!child || child.status === "loading"), parent: dir });
      if (!open || !child) continue;
      walk(folder.path, depth + 1);
      if (child.status === "ready" && child.folders.length === 0 && child.clips.length === 0) {
        rows.push({ kind: "note", key: `${folder.path}\0empty`, text: "Empty", depth: depth + 1 });
      }
    }
    for (const entry of node.clips) rows.push({ kind: "clip", key: entry.path, entry, depth, parent: dir });
  };
  walk(root, 0);
  return rows;
}

/** Index of the first row ending below `top`, given cumulative row tops. */
export function firstRowAt(tops: number[], top: number): number {
  let lo = 0;
  let hi = tops.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (tops[mid] <= top) lo = mid + 1;
    else hi = mid;
  }
  return Math.max(0, lo - 1);
}

/** Re-sort clips by known length once metadata arrives; unknown lengths stay last. */
export function resortByLength(clips: ClipEntry[], sort: ClipSort): ClipEntry[] {
  if (sort.key !== "length") return clips;
  const len = (e: ClipEntry) => (e.meta && !e.meta.error ? e.meta.duration : null);
  return [...clips].sort((a, b) => {
    const x = len(a);
    const y = len(b);
    if (x === null || y === null) return x === y ? 0 : x === null ? 1 : -1;
    return sort.desc ? y - x : x - y;
  });
}

const norm = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "");

/** Whether `child` is `root` or lies under it (case-insensitive for Windows-style paths). */
export function isInside(child: string, root: string | null): boolean {
  if (!root) return false;
  const windows = /^[a-z]:|\\/i.test(root);
  const c = windows ? norm(child).toLowerCase() : norm(child);
  const r = windows ? norm(root).toLowerCase() : norm(root);
  return c === r || c.startsWith(`${r}/`);
}
