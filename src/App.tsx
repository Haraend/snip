import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { BookOpen, Folder, FolderOpen, FolderOutput, Keyboard, ListOrdered, Monitor, Moon, PanelLeftOpen, Pin, Plus, Settings as SettingsIcon, Sun, X } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { toast } from "sonner";
import { ClipList, type ClipListHandle } from "@/components/clip-list";
import { ExportBar, type ExportHandle } from "@/components/export-bar";
import { DEFAULT_PREFS, frameApplies, migratePrefs } from "@/lib/export-prefs";
import { describeFrame, FRAME_DEFAULT, type Frame } from "@/lib/frame";
import * as H from "@/lib/history";
import { FfmpegSetup } from "@/components/ffmpeg-setup";
import { Player, type PlayerHandle, type PlayerStatus } from "@/components/player";
import { GuidePage } from "@/components/guide-page";
import { QueuePage } from "@/components/queue-page";
import { QuitDialog } from "@/components/quit-dialog";
import { SettingsPage } from "@/components/settings-page";
import { AppShell, PageHeader, Sidebar, SidebarHeader, SidebarItem, SidebarSection, SidebarSpacer } from "@/components/shell";
import { ShortcutsDialog } from "@/components/shortcuts";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/misc";
import { Tooltip } from "@/components/ui/tooltip";
import {
  type AppInfo, api, baseName, errorText, type ExportPrefs, isVideo, type MediaInfo, type OpenInfo, type Outcome,
  type Probe, type Settings, type ToolsStatus, VIDEO_EXTS,
} from "@/lib/api";
import { clipFiles } from "@/lib/clip-files";
import { isInside } from "@/lib/clip-tree";
import * as R from "@/lib/reel";
import * as sel from "@/lib/selection";
import { activeOf, describeEdit, fit, full, type Segments } from "@/lib/segments";
import { badge } from "@/lib/queue";
import { cycleTheme, THEME_NAMES, useTheme } from "@/lib/theme";
import { useQueue } from "@/lib/use-queue";
import logo from "../icon.svg";
import { formatMB, formatTime } from "@/lib/time";
import { cn } from "@/lib/utils";

const STRIP_FRAMES = 48;
const LIST_KEY = "snip.list";
const FRAME_KEY = "snip.frame";
const NARROW = 1000;

type View = "player" | "settings" | "queue" | "guide";

function useWindowWidth() {
  const [w, setW] = useState(window.innerWidth);
  useEffect(() => {
    const on = () => setW(window.innerWidth);
    window.addEventListener("resize", on);
    return () => window.removeEventListener("resize", on);
  }, []);
  return w;
}

const isTyping = (t: EventTarget | null) => {
  const el = t as HTMLElement | null;
  return !!el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.tagName === "SELECT" || el.isContentEditable);
};

export default function App() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [tools, setTools] = useState<ToolsStatus | null>(null);
  const [checking, setChecking] = useState(true);
  const [view, setView] = useState<View>("player");
  const [dir, setDir] = useState<string | null>(null);
  const [transientDir, setTransientDir] = useState<string | null>(null);
  const [listReload, setListReload] = useState(0);
  const [listOpen, setListOpen] = useState(() => localStorage.getItem(LIST_KEY) !== "closed");
  const [opened, setOpened] = useState<OpenInfo | null>(null);
  const [probe, setProbe] = useState<Probe | null>(null);
  const [lastPath, setLastPath] = useState<string | null>(null);
  const [status, setStatus] = useState<PlayerStatus>({ kind: "idle" });
  const [duration, setDuration] = useState(0);
  const durationRef = useRef(0);
  const [segs, setSegs] = useState<Segments>(() => full(0));
  const [frames, setFrames] = useState<(string | null)[]>([]);
  const [prefs, setPrefsState] = useState<ExportPrefs>(DEFAULT_PREFS);
  const [frameShown, setFrameShown] = useState(() => localStorage.getItem(FRAME_KEY) !== "hidden");
  const [dragging, setDragging] = useState(false);
  const [shortcuts, setShortcuts] = useState(false);
  const [selection, setSelection] = useState<sel.Selection>(sel.NONE);
  const [reel, setReel] = useState<R.Reel>(R.empty);
  const [missing, setMissing] = useState<string[]>([]);
  const reelRef = useRef(reel);
  // Segments are remembered per video for the session (memory only); the open video's live ones are `segs`.
  const segMemory = useRef<Record<string, Segments>>({});
  const segsRef = useRef(segs);
  segsRef.current = segs;
  // Undo history: memory only, shared by every video (see lib/history.ts). `histRev` re-renders the buttons.
  const hist = useRef(H.empty());
  const [histRev, setHistRev] = useState(0);
  const held = useRef<{ before: Segments; scope: string } | null>(null);
  const seekOnOpen = useRef<string | null>(null);
  // Where a video reopened after a rename or move starts.
  const resume = useRef<{ path: string; time: number } | null>(null);
  // Counts changes made to the segments kept per video from outside the player.
  const [segRev, setSegRev] = useState(0);
  const player = useRef<PlayerHandle>(null);
  const list = useRef<ClipListHandle>(null);
  const chordRef = useRef<(e: KeyboardEvent) => boolean>(() => false);
  const exporter = useRef<ExportHandle>(null);
  const mediaRef = useRef(opened);
  mediaRef.current = opened;
  // Export needs the probe; playback does not.
  const media = useMemo<MediaInfo | null>(() => (opened && probe ? { ...opened, probe } : null), [opened, probe]);
  const width = useWindowWidth();
  const narrow = width < NARROW;
  const ready = !!tools?.ok;

  // ---------- settings ----------

  const saveSettings = useCallback(async (s: Settings) => {
    const next = await api.saveSettings(s);
    setInfo(next);
  }, []);
  const prefsTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const prefsRef = useRef(prefs);
  prefsRef.current = prefs;
  const commitPrefs = useCallback(
    (p: ExportPrefs) => {
      prefsRef.current = p;
      setPrefsState(p);
      clearTimeout(prefsTimer.current);
      prefsTimer.current = setTimeout(() => {
        if (info) void saveSettings({ ...info.settings, export: p }).catch(() => {});
      }, 500);
    },
    [info, saveSettings],
  );

  const recordHistory = useCallback((e: Omit<H.Edit, "at" | "merge"> & { merge?: boolean }) => {
    hist.current = H.record(hist.current, { merge: false, ...e, at: performance.now() });
    setHistRev((n) => n + 1);
  }, []);

  // The crop frame is the one export setting that can be undone.
  const setPrefs = useCallback(
    (p: ExportPrefs) => {
      const was = prefsRef.current.effects.frame;
      commitPrefs(p);
      const now = p.effects.frame;
      if (was === now) return;
      const d = describeFrame(was, now);
      recordHistory({ scope: null, slice: "frame", kind: d.kind, target: null, label: d.label, merge: d.kind !== "reset", before: was, after: now });
    },
    [commitPrefs, recordHistory],
  );

  const setFrame = useCallback((frame: Frame) => setPrefs({ ...prefs, effects: { ...prefs.effects, frame } }), [prefs, setPrefs]);
  const toggleFrame = () => {
    setFrameShown(!frameShown);
    localStorage.setItem(FRAME_KEY, frameShown ? "hidden" : "shown");
  };

  const recheck = useCallback(async () => {
    setChecking(true);
    try {
      setTools(await api.toolsStatus());
    } catch (e) {
      setTools({ ok: false, error: errorText(e), version: null, ffmpeg: null, source: null, hardware: [], formats: [], canDownload: false, downloadSource: null });
    } finally {
      setChecking(false);
    }
  }, []);

  // ---------- clip list ----------

  const loadList = useCallback((d: string | null) => {
    setDir(d);
    setListReload((n) => n + 1);
  }, []);

  // A selection belongs to one location.
  // biome-ignore lint/correctness/useExhaustiveDependencies: runs when the location changes
  useEffect(() => setSelection(sel.NONE), [dir]);

  // ---------- opening media ----------

  useEffect(() => {
    const un = listen<{ path: string; index: number; file: string }>("filmstrip", ({ payload }) => {
      if (payload.path !== mediaRef.current?.path) return;
      setFrames((f) => {
        const next = f.slice();
        next[payload.index] = payload.file;
        return next;
      });
    });
    return () => {
      void un.then((f) => f());
    };
  }, []);

  // Playback starts as soon as the sources are known. Probe, folder list and filmstrip follow.
  const openFile = useCallback(
    async (path: string) => {
      const prev = mediaRef.current;
      if (prev && durationRef.current > 0) segMemory.current[prev.path] = segsRef.current;
      setView("player");
      setLastPath(path);
      setFrames([]);
      setProbe(null);
      setDuration(0);
      durationRef.current = 0;
      setSegs(full(0));
      setStatus({ kind: "loading" });
      let o: OpenInfo;
      try {
        o = await api.openMedia(path);
      } catch (e) {
        setOpened(null);
        mediaRef.current = null;
        setStatus({ kind: "error", message: errorText(e) });
        return;
      }
      mediaRef.current = o;
      setOpened(o);
      if (narrow) setListOpen(false);
      api
        .probeMedia(path)
        .then((p) => {
          if (mediaRef.current !== o) return;
          setProbe(p);
          // The element's own duration wins when it is already known.
          if (durationRef.current > 0) return;
          durationRef.current = p.duration;
          setDuration(p.duration);
          setSegs(restore(p.duration));
        })
        .catch((e) => {
          if (mediaRef.current === o) setStatus({ kind: "error", message: errorText(e) });
        });
      if (o.folder && !isInside(o.folder, dir)) {
        const known = info && (info.folders.includes(o.folder) || info.exportDir === o.folder);
        if (!known) setTransientDir(o.folder);
        void loadList(o.folder);
      }
    },
    [dir, info, loadList, narrow],
  );

  // The filmstrip starts after the first frame is up, so it never competes with it.
  const stripFor = useRef<OpenInfo | null>(null);
  useEffect(() => {
    if (!opened || status.kind !== "ready" || duration <= 0 || stripFor.current === opened) return;
    stripFor.current = opened;
    api
      .filmstrip(opened.path, duration, STRIP_FRAMES)
      .then((have) => {
        if (mediaRef.current === opened) setFrames((f) => have.map((h, i) => h ?? f[i] ?? null));
      })
      .catch(() => {});
  }, [opened, status.kind, duration]);

  // The open video's remembered segments, or one full-length segment the first time.
  const restore = (d: number): Segments => {
    const kept = mediaRef.current ? segMemory.current[mediaRef.current.path] : undefined;
    return kept ? fit(kept, d, d) : full(d);
  };
  const restoreRef = useRef(restore);
  restoreRef.current = restore;
  const onDuration = useCallback((d: number) => {
    // Segments that ran to the old end follow the element's own duration.
    const was = durationRef.current;
    durationRef.current = d;
    setSegs((s) => (was <= 0 ? restoreRef.current(d) : fit(s, d, was)));
    setDuration(d);
  }, []);

  const pickFile = useCallback(async () => {
    const picked = await open({ multiple: false, directory: false, title: "Open a video", filters: [{ name: "Video", extensions: VIDEO_EXTS }] });
    if (typeof picked === "string") void openFile(picked);
  }, [openFile]);

  // ---------- startup ----------

  useEffect(() => {
    (async () => {
      const i = await api.appInfo();
      setInfo(i);
      const saved = migratePrefs(i.settings.export);
      // Every launch starts with a centred crop frame; within a session it stays where it was put, across clips too.
      setPrefsState({ ...saved, effects: { ...saved.effects, frame: FRAME_DEFAULT } });
      // A file opened from the command line may already have set its own folder.
      if (!mediaRef.current) void loadList(i.folders[0] ?? i.exportDir);
      // Off by default; says nothing when up to date or offline.
      if (i.settings.checkUpdatesOnStart)
        void api
          .checkUpdate()
          .then((u) => {
            if (u.available) toast(`Snip ${u.latest} is available`, { duration: Number.POSITIVE_INFINITY, closeButton: true, action: { label: "Release page", onClick: () => void openUrl(u.url).catch((e) => toast.error(errorText(e))) } });
          })
          .catch(() => {});
      await recheck();
    })().catch((e) => toast.error(errorText(e)));
  }, [loadList, recheck]);

  // Thumbnails and durations need ffmpeg: list again once it is found.
  const dirRef = useRef(dir);
  dirRef.current = dir;
  useEffect(() => {
    if (ready && dirRef.current) void loadList(dirRef.current);
  }, [ready, loadList]);

  // Files from the command line / a second launch / macOS "Open with".
  const openRef = useRef(openFile);
  openRef.current = openFile;
  useEffect(() => {
    const take = () =>
      api.takePendingOpen().then((paths) => {
        const last = paths.filter(isVideo).pop() ?? paths.pop();
        if (last) void openRef.current(last);
      });
    void take();
    const un = listen("open-pending", () => void take());
    return () => {
      void un.then((f) => f());
    };
  }, []);

  // Drag a file onto the window.
  useEffect(() => {
    const un = getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === "enter" || p.type === "over") setDragging(true);
      else if (p.type === "leave") setDragging(false);
      else if (p.type === "drop") {
        setDragging(false);
        const file = p.paths.find(isVideo);
        if (file) void openRef.current(file);
        else if (p.paths.length) toast.error("That is not a video file");
      }
    });
    return () => {
      void un.then((f) => f());
    };
  }, []);

  // ---------- reel ----------

  const commitReel = useCallback((next: R.Reel) => {
    reelRef.current = next;
    setReel(next);
  }, []);

  /** A change to the reel that can be undone. */
  const editReel = useCallback(
    (next: R.Reel, label: string) => {
      const was = reelRef.current;
      if (next === was) return;
      recordHistory({ scope: null, slice: "reel", kind: label, target: null, label, before: was, after: next });
      commitReel(next);
    },
    [commitReel, recordHistory],
  );

  /** Add the open video to the reel, or take it out when it is already there. */
  const toggleReel = useCallback(() => {
    const o = mediaRef.current;
    if (!o || durationRef.current <= 0) return;
    const source = durationRef.current;
    const had = R.indexOf(reelRef.current, o.path) >= 0;
    const next = R.toggle(reelRef.current, { input: o.path, name: o.name, source, thumb: frames[R.thumbIndex()] ?? null });
    editReel(next, had ? "remove from reel" : "add to reel");
    toast(had ? "Removed from the reel" : `Reel: ${next.list.length} ${next.list.length === 1 ? "video" : "videos"}`, { duration: 1500 });
  }, [frames, editReel]);

  /** Select a reel video and show it with its segments. */
  const selectVideo = useCallback(
    (i: number) => {
      const next = R.select(reelRef.current, i);
      commitReel(next);
      const v = next.list[i];
      if (!v) return;
      if (mediaRef.current?.path === v.input) player.current?.seekTo(activeOf(segsRef.current).start);
      else {
        seekOnOpen.current = v.input;
        void openFile(v.input);
      }
    },
    [commitReel, openFile],
  );
  const files = clipFiles({
    mediaRef, durationRef, segMemory, segsRef, reelRef, hist, player, resume, setSelection, commitReel, editReel, openFile,
    changed: () => {
      setSegRev((n) => n + 1);
      setHistRev((n) => n + 1);
    },
  });
  const reelKeys = useRef({ toggle: toggleReel, select: selectVideo });
  reelKeys.current = { toggle: toggleReel, select: selectVideo };

  // A video opened from the reel starts at its active segment; one opened any other way that is in the reel gets selected.
  useEffect(() => {
    if (!opened || duration <= 0 || status.kind !== "ready") return;
    if (resume.current?.path === opened.path) {
      player.current?.seekTo(resume.current.time);
      resume.current = null;
      seekOnOpen.current = null;
    } else if (seekOnOpen.current === opened.path) {
      seekOnOpen.current = null;
      player.current?.seekTo(activeOf(segsRef.current).start);
    }
    const at = R.indexOf(reelRef.current, opened.path);
    if (at >= 0 && at !== reelRef.current.selected) commitReel(R.select(reelRef.current, at));
  }, [opened, duration, status.kind, commitReel]);

  // Thumbnails come from the filmstrip of the video that is open.
  // biome-ignore lint/correctness/useExhaustiveDependencies: reelRef holds the current reel
  useEffect(() => {
    if (!opened) return;
    let next = reelRef.current;
    for (const x of next.list) {
      const f = !x.thumb && x.input === opened.path ? frames[R.thumbIndex()] : null;
      if (f) next = R.setThumb(next, x.id, f);
    }
    if (next !== reelRef.current) commitReel(next);
  }, [frames, reel.list, opened, commitReel]);

  // Videos whose file is gone are flagged: now, and whenever the window is focused.
  const inputs = useMemo(() => [...new Set(reel.list.map((x) => x.input))], [reel.list]);
  const inputsKey = inputs.join("\n");
  // biome-ignore lint/correctness/useExhaustiveDependencies: `inputs` follows `inputsKey`; adding a video checks again
  useEffect(() => {
    if (inputs.length === 0) {
      setMissing((m) => (m.length ? [] : m));
      return;
    }
    let stale = false;
    const check = () =>
      api
        .missingFiles(inputs)
        .then((m) => !stale && setMissing((prev) => (prev.length === m.length && prev.every((x, i) => x === m[i]) ? prev : m)))
        .catch(() => {});
    void check();
    window.addEventListener("focus", check);
    return () => {
      stale = true;
      window.removeEventListener("focus", check);
    };
  }, [inputsKey, reel.list.length]);

  // Every reel video's current segments: the open one live, the others as remembered.
  const reelSegments = useMemo(() => (opened && duration > 0 ? { ...segMemory.current, [opened.path]: segs } : { ...segMemory.current }), [opened, duration, segs, segRev]);

  // ---------- undo and redo ----------

  /** The open video's path, or null while none is ready. */
  const openScope = () => (mediaRef.current && durationRef.current > 0 ? mediaRef.current.path : null);

  /** Every change to the open video's segments goes through here. A drag in progress is one step, recorded on release. */
  const editSegs = useCallback(
    (next: Segments) => {
      const was = segsRef.current;
      segsRef.current = next;
      setSegs(next);
      const scope = openScope();
      const d = describeEdit(was, next);
      if (!d || !scope || held.current) return;
      recordHistory({ scope, slice: "segs", kind: d.kind, target: d.target, label: d.label, merge: ["move", "trim", "speed", "volume"].includes(d.kind), before: was, after: next });
    },
    [recordHistory],
  );
  const hold = useCallback(
    (on: boolean) => {
      const scope = openScope();
      if (on) held.current = scope ? { before: segsRef.current, scope } : null;
      else if (held.current) {
        const { before, scope: at } = held.current;
        held.current = null;
        const d = describeEdit(before, segsRef.current);
        if (d && at === openScope()) recordHistory({ scope: at, slice: "segs", kind: d.kind, target: d.target, label: d.label, before, after: segsRef.current });
      }
    },
    [recordHistory],
  );

  const stepHistory = useCallback((dir: "undo" | "redo") => {
    const moved = (dir === "undo" ? H.undo : H.redo)(hist.current, openScope());
    if (!moved) return;
    hist.current = moved.history;
    setHistRev((n) => n + 1);
    const { step } = moved;
    const value = dir === "undo" ? step.before : step.after;
    if (step.slice === "segs") {
      segsRef.current = value as Segments;
      setSegs(value as Segments);
    } else if (step.slice === "reel") {
      // Thumbnails found since then stay.
      const have = new Map(reelRef.current.list.map((x) => [x.id, x.thumb]));
      const next = value as R.Reel;
      commitReel({ ...next, list: next.list.map((x) => (x.thumb ? x : { ...x, thumb: have.get(x.id) ?? null })) });
    } else {
      const p = prefsRef.current;
      commitPrefs({ ...p, effects: { ...p.effects, frame: value as Frame } });
    }
    toast(`${dir === "undo" ? "Undo" : "Redo"}: ${step.label}`, { duration: 1500 });
  }, [commitReel, commitPrefs]);
  const historyKeys = useRef(stepHistory);
  historyKeys.current = stepHistory;
  const scope = opened && duration > 0 ? opened.path : null;
  // biome-ignore lint/correctness/useExhaustiveDependencies: `histRev` follows the history ref
  const [canUndo, canRedo] = useMemo(() => [H.canUndo(hist.current, scope), H.canRedo(hist.current, scope)], [histRev, scope]);

  // ---------- keyboard ----------

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (document.querySelector("[role=dialog], [role=listbox], [role=menu]")) return;
      const mod = e.ctrlKey || e.metaKey;
      if (mod && (e.key === "o" || e.key === "O")) {
        e.preventDefault();
        void pickFile();
        return;
      }
      if (mod && !e.shiftKey && (e.key === "e" || e.key === "E")) {
        e.preventDefault();
        exporter.current?.start();
        return;
      }
      if (mod && (e.key === "j" || e.key === "J")) {
        e.preventDefault();
        exporter.current?.toggleJoin();
        return;
      }
      if (mod && e.shiftKey && (e.key === "c" || e.key === "C") && !isTyping(e.target)) {
        e.preventDefault();
        exporter.current?.copyResult();
        return;
      }
      if (mod && !e.altKey && view === "player" && !isTyping(e.target)) {
        const k = e.key.toLowerCase();
        const dir = k === "z" && !e.shiftKey ? "undo" : k === "y" || (k === "z" && e.shiftKey) ? "redo" : null;
        if (dir) {
          e.preventDefault();
          historyKeys.current(dir);
          return;
        }
      }
      if (mod && !e.altKey && view === "player" && (e.key === "ArrowLeft" || e.key === "ArrowRight") && !isTyping(e.target)) {
        e.preventDefault();
        player.current?.moveSegment(e.key === "ArrowLeft" ? -1 : 1, e.shiftKey);
        return;
      }
      if (mod && !e.altKey && chordRef.current(e)) {
        e.preventDefault();
        return;
      }
      if (e.key === "F5" && !e.altKey && view === "player") {
        e.preventDefault();
        list.current?.refresh();
        return;
      }
      if (e.key === "F1") {
        e.preventDefault();
        setView((v) => (v === "guide" ? "player" : "guide"));
        return;
      }
      if (e.key === "Escape" && view !== "player" && !isTyping(e.target)) {
        setView("player");
        return;
      }
      if (e.key === "F2" && !mod && !e.altKey && view === "player") {
        e.preventDefault();
        exporter.current?.focusName();
        return;
      }
      if (mod && e.shiftKey && (e.key === "r" || e.key === "R")) {
        e.preventDefault();
        exporter.current?.startReel();
        return;
      }
      if (e.altKey && !mod && !isTyping(e.target) && view === "player") {
        if (e.shiftKey && e.code.startsWith("Arrow")) {
          e.preventDefault();
          exporter.current?.nudgeFrame(e.code === "ArrowLeft" ? -1 : e.code === "ArrowRight" ? 1 : 0, e.code === "ArrowUp" ? -1 : e.code === "ArrowDown" ? 1 : 0);
          return;
        }
        const r = reelRef.current;
        const keys = reelKeys.current;
        const acts: Record<string, () => void> = {
          ArrowLeft: () => editReel(R.shift(r, -1), "move video"),
          ArrowRight: () => editReel(R.shift(r, 1), "move video"),
          Delete: () => (e.shiftKey ? editReel(R.clear(r), "clear reel") : editReel(R.remove(r), "remove video")),
          Backspace: () => (e.shiftKey ? editReel(R.clear(r), "clear reel") : editReel(R.remove(r), "remove video")),
          BracketLeft: () => keys.select(R.step(r, -1).selected),
          BracketRight: () => keys.select(R.step(r, 1).selected),
          KeyC: () => exporter.current?.cycleTransition(e.shiftKey ? -1 : 1),
        };
        const fn = r.list.length > 0 || e.code === "KeyC" ? acts[e.code] : undefined;
        if (fn) {
          e.preventDefault();
          fn();
        }
        return;
      }
      if (mod || e.altKey || isTyping(e.target) || view !== "player") return;
      // A focused select, menu button or slider keeps the keys it uses itself.
      const own = (e.target as HTMLElement | null)?.closest?.("[role=combobox],[aria-haspopup=menu],[role=slider]");
      if (own && [" ", "Enter", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(e.key)) return;
      const p = player.current;
      if (!p) return;
      const k = e.key;
      const handled: Record<string, () => void> = {
        " ": () => p.togglePlay(),
        k: () => p.togglePlay(),
        j: () => p.seekBy(-5),
        l: () => p.seekBy(5),
        ArrowLeft: () => p.seekBy(e.shiftKey ? -5 : -1),
        ArrowRight: () => p.seekBy(e.shiftKey ? 5 : 1),
        ",": () => p.step(-1),
        ".": () => p.step(1),
        i: () => p.setIn(),
        I: () => p.jumpIn(),
        o: () => p.setOut(),
        O: () => p.jumpOut(),
        m: () => p.toggleMute(),
        M: () => p.muteSegment(),
        "<": () => p.speedBy(-1),
        ">": () => p.speedBy(1),
        t: () => exporter.current?.openTracks(),
        T: () => exporter.current?.toggleAudioMode(),
        a: () => exporter.current?.cycleAspect(1),
        A: () => exporter.current?.cycleAspect(-1),
        b: () => exporter.current?.toggleFill(),
        c: () => exporter.current?.toggleFrame(),
        "+": () => exporter.current?.zoomFrame(1),
        "=": () => exporter.current?.zoomFrame(1),
        "-": () => exporter.current?.zoomFrame(-1),
        "0": () => exporter.current?.resetFrame(),
        Home: () => p.toStart(),
        End: () => p.toEnd(),
        ArrowUp: () => p.volumeBy(0.05),
        ArrowDown: () => p.volumeBy(-0.05),
        Escape: () => (document.activeElement as HTMLElement | null)?.blur(),
        p: () => p.playSelection(),
        n: () => p.addSegment(),
        d: () => p.focusLength(),
        Delete: () => p.removeSegment(),
        Backspace: () => p.removeSegment(),
        "[": () => p.prevSegment(),
        "]": () => p.nextSegment(),
        r: () => reelKeys.current.toggle(),
        "?": () => setShortcuts(true),
      };
      const fn = handled[k];
      if (!fn) return;
      e.preventDefault();
      if (document.activeElement instanceof HTMLButtonElement) document.activeElement.blur();
      fn();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [pickFile, view, commitReel, editReel]);

  // ---------- sidebar ----------

  const folders = info?.folders ?? [];
  const exportDir = info?.exportDir ?? "";
  const places = useMemo(() => [...new Set([...folders, exportDir])].filter(Boolean), [folders, exportDir]);
  const showTransient = transientDir && !folders.includes(transientDir) && transientDir !== exportDir;
  const setFolders = (f: string[]) => info && saveSettings({ ...info.settings, folders: f }).catch((e) => toast.error(errorText(e)));
  const addFolder = async () => {
    const d = await open({ directory: true, title: "Add a folder" });
    if (typeof d === "string" && info) {
      await setFolders([...folders.filter((f) => f !== d), d]);
      setView("player");
      void loadList(d);
    }
  };
  const go = (d: string) => {
    setView("player");
    if (narrow) setListOpen(true);
    if (d === exportDir) void api.ensureDir(d).catch(() => {});
    void loadList(d);
  };

  const onExported = useCallback(
    (o: Outcome) => {
      if (dir && o.output.startsWith(dir)) void loadList(dir);
    },
    [dir, loadList],
  );
  const queue = useQueue(onExported);
  const theme = useTheme();

  const toggleList = (v: boolean) => {
    setListOpen(v);
    try {
      localStorage.setItem(LIST_KEY, v ? "open" : "closed");
    } catch {
      /* storage unavailable */
    }
  };

  const exportSelected = () => {
    if (sel.count(selection) > 0) exporter.current?.startFiles(sel.paths(selection));
  };

  // Ctrl/Cmd chords; returns whether the key was one of them.
  chordRef.current = (e: KeyboardEvent): boolean => {
      const typing = isTyping(e.target);
      const shift = e.shiftKey;
      const k = e.key.toLowerCase();
      if (e.code === "Comma") {
        if (shift) setView((v) => (v === "settings" ? "player" : "settings"));
        else exporter.current?.openSettings();
        return true;
      }
      if (view !== "player" && !(shift && (k === "n" || k === "t" || k === "q"))) return false;
      if (!shift) {
        switch (k) {
          case "b":
            toggleList(!listOpen);
            return true;
          case "f":
            toggleList(true);
            requestAnimationFrame(() => list.current?.focusFilter());
            return true;
          case "arrowdown":
          case "arrowup":
            if (typing) return false;
            list.current?.step(k === "arrowdown" ? 1 : -1);
            return true;
        }
        if (/^[0-9]$/.test(e.key)) {
          const to = e.key === "0" ? exportDir : folders[Number(e.key) - 1];
          if (to) go(to);
          return true;
        }
        return false;
      }
      switch (k) {
        case "s":
          player.current?.grabFrame();
          return true;
        case "e":
          exporter.current?.copyExport();
          return true;
        case "o":
          exporter.current?.openFolder();
          return true;
        case "x":
          exporter.current?.cancel();
          return true;
        case "b":
          exportSelected();
          return true;
        case "l":
          list.current?.openSort();
          return true;
        case "d":
          list.current?.toggleDirection();
          return true;
        case "n":
          void addFolder();
          return true;
        case "t":
          cycleTheme();
          return true;
        case "q":
          setView((v) => (v === "queue" ? "player" : "queue"));
          return true;
        case "p":
          // Pin the opened file's folder, or unpin the current pinned one.
          if (showTransient && dir === transientDir) void setFolders([...folders, transientDir]);
          else if (dir && folders.includes(dir)) void setFolders(folders.filter((f) => f !== dir));
          return true;
        case "enter":
          if (mediaRef.current) void api.reveal(mediaRef.current.path).catch((err) => toast.error(errorText(err)));
          return true;
      }
      return false;
  };


  const headerMeta = useMemo(() => {
    if (!probe) return null;
    const v = probe.video;
    return [
      v ? `${v.width}×${v.height}` : null,
      v ? `${Math.round(v.fps * 100) / 100} fps` : null,
      v?.codec.toUpperCase(),
      probe.audio.length > 1 ? `${probe.audio.length} audio tracks` : null,
      formatTime(duration, 0),
      formatMB(probe.size),
    ]
      .filter(Boolean)
      .join(" · ");
  }, [probe, duration]);

  const listTitle = dir === exportDir ? "Exports" : dir ? baseName(dir) : "Clips";
  const listVisible = listOpen && view === "player";

  return (
    <AppShell
      sidebar={
        <Sidebar>
          <SidebarHeader logo={logo} name="Snip" trailing={info && <span className="text-xs text-fg-faint tabular">{info.version}</span>} />
          <SidebarSection label="Locations">
            {folders.map((f) => (
              <FolderItem key={f} path={f} active={view === "player" && dir === f} onClick={() => go(f)} action={{ icon: <X />, label: "Remove from sidebar", run: () => void setFolders(folders.filter((x) => x !== f)) }} />
            ))}
            {showTransient && (
              <FolderItem
                path={transientDir}
                icon={<FolderOpen />}
                active={view === "player" && dir === transientDir}
                onClick={() => go(transientDir)}
                action={{ icon: <Pin />, label: "Pin to sidebar", run: () => void setFolders([...folders, transientDir]) }}
              />
            )}
            <SidebarItem icon={<FolderOutput />} active={view === "player" && dir === exportDir} onClick={() => go(exportDir)} title={exportDir}>
              Exports
            </SidebarItem>
            <SidebarItem icon={<Plus />} onClick={() => void addFolder()}>
              Add folder
            </SidebarItem>
          </SidebarSection>
          <SidebarSpacer />
          <SidebarSection className="pb-2">
            <SidebarItem icon={<BookOpen />} active={view === "guide"} onClick={() => setView("guide")}>
              Guide
            </SidebarItem>
            <SidebarItem icon={<ListOrdered />} active={view === "queue"} onClick={() => setView("queue")} trailing={badge(queue.jobs, queue.progress)}>
              Queue
            </SidebarItem>
            <SidebarItem icon={<SettingsIcon />} active={view === "settings"} onClick={() => setView("settings")}>
              Settings
            </SidebarItem>
          </SidebarSection>
        </Sidebar>
      }
    >
      {!ready && !checking ? (
        <FfmpegSetup
          status={tools}
          checking={checking}
          os={info?.os ?? ""}
          onRecheck={recheck}
          onLocated={async (p) => {
            if (!info) return;
            await saveSettings({ ...info.settings, ffmpegPath: p });
            await recheck();
          }}
        />
      ) : view === "settings" && info ? (
        <SettingsPage info={info} tools={tools} onSave={saveSettings} onRecheck={recheck} onShortcuts={() => setShortcuts(true)} onGuide={() => setView("guide")} />
      ) : view === "guide" ? (
        <GuidePage />
      ) : view === "queue" ? (
        <QueuePage queue={queue} />
      ) : (
        <div className="relative flex min-h-0 flex-1">
          <ClipList
            ref={list}
            hidden={!listVisible}
            selection={selection}
            exportSettings={prefs}
            tools={tools}
            gpu={info?.settings.gpu ?? true}
            onSelection={setSelection}
            onExportFiles={(paths) => exporter.current?.startFiles(paths)}
            className={cn(narrow && "absolute inset-y-0 left-0 z-30 shadow-pop")}
            title={listTitle}
            dir={dir}
            reloadKey={listReload}
            settings={info?.settings ?? null}
            activePath={opened?.path ?? null}
            canTrash={dir === exportDir}
            ready={ready}
            places={places}
            inReel={(p) => R.indexOf(reel, p) >= 0}
            onAddToReel={(clips) => void files.addToReel(clips)}
            onRename={files.rename}
            onMove={files.move}
            onOpen={(e) => void openFile(e.path)}
            onCollapse={() => toggleList(false)}
          />
          <div className="flex min-w-0 flex-1 flex-col">
            <PageHeader
              title={
                <span className="flex items-center gap-2">
                  {!listVisible && (
                    <Tooltip label={<>Show list <Kbd>Ctrl</Kbd> <Kbd>B</Kbd></>}>
                      <Button variant="ghost" size="icon-sm" aria-label="Show list" className="-ml-2" onClick={() => toggleList(true)}>
                        <PanelLeftOpen />
                      </Button>
                    </Tooltip>
                  )}
                  <span className="truncate" title={opened?.path}>
                    {opened?.name ?? "No clip open"}
                  </span>
                </span>
              }
              description={
                headerMeta && (
                  <span className="flex items-center gap-2 tabular">
                    <span className="truncate">{headerMeta}</span>
                  </span>
                )
              }
              actions={
                <>
                  <Tooltip label={<>Keyboard shortcuts <Kbd>?</Kbd></>}>
                    <Button variant="ghost" size="icon" aria-label="Keyboard shortcuts" onClick={() => setShortcuts(true)}>
                      <Keyboard />
                    </Button>
                  </Tooltip>
                  <Tooltip label={<>Theme: {THEME_NAMES[theme.pref]} <Kbd>Ctrl</Kbd> <Kbd>Shift</Kbd> <Kbd>T</Kbd></>}>
                    <Button variant="ghost" size="icon" aria-label={`Theme: ${THEME_NAMES[theme.pref]}`} onClick={cycleTheme}>
                      {theme.pref === "system" ? <Monitor /> : theme.pref === "dark" ? <Moon /> : <Sun />}
                    </Button>
                  </Tooltip>
                  <Tooltip label={<>Open a file <Kbd>Ctrl</Kbd> <Kbd>O</Kbd></>}>
                    <Button onClick={() => void pickFile()}>
                      <FolderOpen />
                      Open
                    </Button>
                  </Tooltip>
                </>
              }
            />
            <Player
              ref={player}
              open={opened}
              video={probe?.video ?? null}
              status={status}
              fps={probe?.video?.fps ?? 30}
              duration={duration}
              segments={segs}
              frames={frames}
              hasMedia={!!opened}
              onDuration={onDuration}
              onSegments={editSegs}
              onHold={hold}
              canUndo={canUndo}
              canRedo={canRedo}
              onHistory={stepHistory}
              onStatus={setStatus}
              onOpen={() => void pickFile()}
              onRetry={() => lastPath && void openFile(lastPath)}
              inReel={!!opened && R.indexOf(reel, opened.path) >= 0}
              onToggleReel={toggleReel}
              frameSettings={frameShown && frameApplies(prefs.effects, { copy: prefs.goal.kind === "copy", tools }, prefs.format) ? prefs : null}
              onFrame={setFrame}
            />
            <ExportBar
              ref={exporter}
              media={media}
              segments={segs}
              prefs={prefs}
              onPrefs={setPrefs}
              tools={tools}
              gpu={info?.settings.gpu ?? true}
              presets={info?.sizePresets ?? []}
              exportDir={exportDir}
              outputDir={info?.settings.outputDir ?? null}
              onExportDir={(dir) => info && saveSettings({ ...info.settings, outputDir: dir }).catch((e) => toast.error(errorText(e)))}
              ready={!!media}
              queue={queue}
              onOpenQueue={() => setView("queue")}
              reel={reel}
              missing={missing}
              reelSegments={reelSegments}
              onSelectPiece={selectVideo}
              onRemovePiece={(i) => editReel(R.remove(reelRef.current, i), "remove video")}
              onMovePiece={(from, to) => editReel(R.move(reelRef.current, from, to), "move video")}
              onClearReel={() => editReel(R.clear(reelRef.current), "clear reel")}
              onToggleFrame={toggleFrame}
            />
          </div>
        </div>
      )}
      {dragging && (
        <div className="pointer-events-none fixed inset-2 z-50 flex items-center justify-center rounded-lg border-2 border-dashed border-accent bg-overlay">
          <span className="rounded-md bg-raised px-3 py-2 text-sm shadow-pop">Drop to open</span>
        </div>
      )}
      <ShortcutsDialog open={shortcuts} onOpenChange={setShortcuts} />
      <QuitDialog jobs={queue.jobs} />
    </AppShell>
  );
}

function FolderItem({
  path,
  icon = <Folder />,
  active,
  onClick,
  action,
}: {
  path: string;
  icon?: ReactNode;
  active: boolean;
  onClick: () => void;
  action: { icon: ReactNode; label: string; run: () => void };
}) {
  return (
    <div className="group relative">
      <SidebarItem icon={icon} active={active} onClick={onClick} title={path} className="pr-8">
        {baseName(path)}
      </SidebarItem>
      <Tooltip label={action.label}>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={action.label}
          className="absolute top-0.5 right-0.5 opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
          onClick={action.run}
        >
          {action.icon}
        </Button>
      </Tooltip>
    </div>
  );
}
