import type { Dispatch, RefObject, SetStateAction } from "react";
import { toast } from "sonner";
import type { PlayerHandle } from "@/components/player";
import { api, type ClipEntry, errorText, type MoveReport, type OpenInfo } from "./api.ts";
import { followHistory, followReel, followSegments, followSelection, follow, type Moves } from "./follow.ts";
import type * as H from "./history.ts";
import { fileName } from "./names.ts";
import * as R from "./reel.ts";
import type * as sel from "./selection.ts";
import type { Segments } from "./segments.ts";

/** What the app keeps that is named by a clip's path. */
export interface ClipState {
  mediaRef: RefObject<OpenInfo | null>;
  durationRef: RefObject<number>;
  segMemory: RefObject<Record<string, Segments>>;
  segsRef: RefObject<Segments>;
  reelRef: RefObject<R.Reel>;
  hist: RefObject<H.History>;
  player: RefObject<PlayerHandle | null>;
  /** Where the next opened video starts, once it is ready. */
  resume: RefObject<{ path: string; time: number } | null>;
  setSelection: Dispatch<SetStateAction<sel.Selection>>;
  commitReel: (r: R.Reel) => void;
  editReel: (r: R.Reel, label: string) => void;
  openFile: (path: string) => Promise<void>;
  /** The segments and history were replaced: draw them again. */
  changed: () => void;
}

const later = (ms: number) => new Promise((done) => setTimeout(done, ms));

/** Renaming, moving and reel-adding of clips, and everything that must follow a file to its new path. Call it in render: it only closes over `c`. */
export function clipFiles(c: ClipState) {
  const apply = (moves: Moves) => {
    const open = c.mediaRef.current;
    if (open && moves.has(open.path) && c.durationRef.current > 0) c.segMemory.current[open.path] = c.segsRef.current;
    c.segMemory.current = followSegments(c.segMemory.current, moves);
    c.commitReel(followReel(c.reelRef.current, moves));
    c.hist.current = followHistory(c.hist.current, moves);
    c.setSelection((s) => followSelection(s, moves));
    c.changed();
  };

  /** Run a file operation. A video that is open lets go of its file first and opens again, at the same time, under its new path. */
  const around = async <T>(paths: string[], run: () => Promise<T>, moved: (r: T) => Moves): Promise<T> => {
    const open = c.mediaRef.current;
    const hit = open && paths.includes(open.path) && c.durationRef.current > 0 ? open : null;
    const time = hit ? (c.player.current?.position() ?? 0) : 0;
    if (hit) {
      c.player.current?.release();
      await later(50);
    }
    let result: T | undefined;
    let failure: unknown;
    try {
      result = await run();
    } catch (e) {
      failure = e;
    }
    const moves = result === undefined ? new Map<string, string>() : moved(result);
    if (moves.size > 0) apply(moves);
    if (hit) {
      const to = follow(moves, hit.path);
      c.resume.current = { path: to, time };
      if (to !== hit.path) c.mediaRef.current = { ...hit, path: to, name: fileName(to) };
      void c.openFile(to);
    }
    if (failure !== undefined) throw failure;
    return result as T;
  };

  const rename = (path: string, name: string) => around([path], () => api.renameFile(path, name), (to): Moves => new Map([[path, to]]));

  const move = (paths: string[], dir: string): Promise<MoveReport> => around(paths, () => api.moveFiles(paths, dir), (r) => new Map(r.moved.map((m) => [m.from, m.to])));

  /** Each clip as a whole video at the end of the reel, in the order given; clips in it already are skipped. */
  const addToReel = async (clips: ClipEntry[]) => {
    const fresh = clips.filter((e) => R.indexOf(c.reelRef.current, e.path) < 0);
    if (fresh.length === 0) return void toast("Already in the reel", { duration: 1500 });
    const found = await Promise.all(
      fresh.map(async (e): Promise<R.NewVideo | null> => {
        try {
          const source = e.meta && !e.meta.error && e.meta.duration > 0 ? e.meta.duration : (await api.probeMedia(e.path)).duration;
          return { input: e.path, name: e.name, source, thumb: e.thumb };
        } catch (err) {
          toast.error(`${e.name}: ${errorText(err)}`);
          return null;
        }
      }),
    );
    const items = found.filter((x) => x !== null);
    const next = R.addMissing(c.reelRef.current, items);
    c.editReel(next, "add to reel");
    if (items.length > 0) toast(`Reel: ${next.list.length} ${next.list.length === 1 ? "video" : "videos"}`, { duration: 1500 });
  };

  return { rename, move, addToReel };
}
