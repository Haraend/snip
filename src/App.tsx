import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { Folder, FolderOpen, FolderOutput, Keyboard, PanelLeftOpen, Pin, Plus, Scissors, Settings as SettingsIcon, X } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { toast } from "sonner";
import { ClipList } from "@/components/clip-list";
import { ExportBar, type ExportHandle } from "@/components/export-bar";
import { DEFAULT_PREFS } from "@/lib/export-prefs";
import { FfmpegSetup } from "@/components/ffmpeg-setup";
import { Player, type PlayerHandle, type PlayerStatus } from "@/components/player";
import { SettingsPage } from "@/components/settings-page";
import { AppShell, PageHeader, Sidebar, SidebarFooter, SidebarHeader, SidebarItem, SidebarSection, SidebarSpacer, ThemeSwitch } from "@/components/shell";
import { ShortcutsDialog } from "@/components/shortcuts";
import type { Selection } from "@/components/timeline";
import { Button } from "@/components/ui/button";
import { Badge, Kbd } from "@/components/ui/misc";
import { Tooltip } from "@/components/ui/tooltip";
import {
  type AppInfo, api, baseName, type ClipEntry, errorText, type ExportPrefs, isVideo, type MediaInfo, type MediaSrc, type Outcome,
  type Settings, srcUrl, type ToolsStatus, VIDEO_EXTS,
} from "@/lib/api";
import { formatMB, formatTime } from "@/lib/time";
import { cn } from "@/lib/utils";

const STRIP_FRAMES = 48;
const LIST_KEY = "snip.list";
const NARROW = 1000;

type View = "player" | "settings";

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
  const [entries, setEntries] = useState<ClipEntry[]>([]);
  const [listLoading, setListLoading] = useState(false);
  const [listError, setListError] = useState<string | null>(null);
  const [listOpen, setListOpen] = useState(() => localStorage.getItem(LIST_KEY) !== "closed");
  const [media, setMedia] = useState<MediaInfo | null>(null);
  const [lastPath, setLastPath] = useState<string | null>(null);
  const [src, setSrc] = useState<string | null>(null);
  const [proxied, setProxied] = useState<0 | 1 | 2>(0);
  const [status, setStatus] = useState<PlayerStatus>({ kind: "idle" });
  const [duration, setDuration] = useState(0);
  const [sel, setSel] = useState<Selection>({ start: 0, end: 0 });
  const [frames, setFrames] = useState<(string | null)[]>([]);
  const [prefs, setPrefsState] = useState<ExportPrefs>(DEFAULT_PREFS);
  const [dragging, setDragging] = useState(false);
  const [shortcuts, setShortcuts] = useState(false);
  const player = useRef<PlayerHandle>(null);
  const exporter = useRef<ExportHandle>(null);
  const mediaRef = useRef(media);
  mediaRef.current = media;
  const width = useWindowWidth();
  const narrow = width < NARROW;
  const ready = !!tools?.ok;

  // ---------- settings ----------

  const saveSettings = useCallback(async (s: Settings) => {
    const next = await api.saveSettings(s);
    setInfo(next);
  }, []);
  const prefsTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const setPrefs = useCallback(
    (p: ExportPrefs) => {
      setPrefsState(p);
      clearTimeout(prefsTimer.current);
      prefsTimer.current = setTimeout(() => {
        if (info) void saveSettings({ ...info.settings, export: p }).catch(() => {});
      }, 500);
    },
    [info, saveSettings],
  );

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

  const loadList = useCallback(async (d: string | null) => {
    setDir(d);
    setListError(null);
    if (!d) {
      setEntries([]);
      return;
    }
    setListLoading(true);
    try {
      setEntries(await api.listFolder(d));
    } catch (e) {
      setEntries([]);
      setListError(errorText(e));
    } finally {
      setListLoading(false);
    }
  }, []);

  useEffect(() => {
    const un = listen<ClipEntry>("clip-meta", ({ payload }) => setEntries((es) => es.map((e) => (e.path === payload.path ? payload : e))));
    return () => {
      void un.then((f) => f());
    };
  }, []);

  // ---------- opening media ----------

  const playSource = useCallback((m: MediaSrc, stage: 0 | 1 | 2) => {
    setSrc(srcUrl(m));
    setProxied(stage);
    setStatus({ kind: "loading" });
  }, []);

  const makeProxy = useCallback(
    async (m: MediaInfo, transcode: boolean) => {
      const willTranscode = transcode || m.probe.video?.codec !== "h264";
      setSrc(null);
      setStatus({ kind: "proxy", percent: null, transcode: willTranscode });
      try {
        const p = await api.makeProxy(m.path, transcode);
        if (mediaRef.current?.path === m.path) playSource(p, transcode ? 2 : 1);
      } catch (e) {
        if (mediaRef.current?.path !== m.path) return;
        const msg = errorText(e);
        setStatus(msg === "Cancelled" ? { kind: "error", message: "Preview cancelled" } : { kind: "error", message: msg });
      }
    },
    [playSource],
  );

  useEffect(() => {
    const un = listen<{ path: string; percent: number | null }>("proxy-progress", ({ payload }) => {
      if (payload.path !== mediaRef.current?.path) return;
      setStatus((s) => (s.kind === "proxy" ? { ...s, percent: payload.percent } : s));
    });
    const un2 = listen<{ path: string; index: number; file: string }>("filmstrip", ({ payload }) => {
      if (payload.path !== mediaRef.current?.path) return;
      setFrames((f) => {
        const next = f.slice();
        next[payload.index] = payload.file;
        return next;
      });
    });
    return () => {
      void un.then((f) => f());
      void un2.then((f) => f());
    };
  }, []);

  const openFile = useCallback(
    async (path: string) => {
      setView("player");
      setLastPath(path);
      setSrc(null);
      setFrames([]);
      setStatus({ kind: "loading" });
      let m: MediaInfo;
      try {
        m = await api.openMedia(path);
      } catch (e) {
        setMedia(null);
        setStatus({ kind: "error", message: errorText(e) });
        return;
      }
      setMedia(m);
      mediaRef.current = m;
      const d = m.probe.duration;
      setDuration(d);
      setSel({ start: 0, end: d });
      if (m.folder && m.folder !== dir) {
        const known = info && (info.folders.includes(m.folder) || info.exportDir === m.folder);
        if (!known) setTransientDir(m.folder);
        void loadList(m.folder);
      }
      if (narrow) setListOpen(false);
      if (m.proxy) playSource(m.proxy, 1);
      else if (m.needsProxy) void makeProxy(m, false);
      else playSource(m.src, 0);
      api
        .filmstrip(m.path, d, STRIP_FRAMES)
        .then((have) => {
          if (mediaRef.current?.path === m.path) setFrames((f) => have.map((h, i) => h ?? f[i] ?? null));
        })
        .catch(() => {});
    },
    [dir, info, loadList, makeProxy, narrow, playSource],
  );

  const onVideoError = useCallback(
    (message: string) => {
      const m = mediaRef.current;
      if (!m) return;
      if (proxied === 0) void makeProxy(m, false);
      else if (proxied === 1) void makeProxy(m, true);
      else setStatus({ kind: "error", message });
    },
    [proxied, makeProxy],
  );

  const onDuration = useCallback((d: number) => {
    setStatus({ kind: "ready" });
    setDuration((old) => {
      // Keep a full-length selection full-length when the element knows the duration better.
      setSel((s) => (Math.abs(s.end - old) < 0.01 || s.end > d ? { start: Math.min(s.start, d), end: d } : s));
      return d;
    });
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
      setPrefsState({ ...DEFAULT_PREFS, goal: { kind: "size", mb: i.sizePresets[0]?.mb ?? 10 }, ...(i.settings.export ?? {}) });
      void loadList(i.folders[0] ?? i.exportDir);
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
    if (!ready) return;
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
  }, [ready]);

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
      if (mod && (e.key === "e" || e.key === "E")) {
        e.preventDefault();
        exporter.current?.start();
        return;
      }
      if (mod || e.altKey || isTyping(e.target) || view !== "player") return;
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
        p: () => p.playSelection(),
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
  }, [pickFile, view]);

  // ---------- sidebar ----------

  const folders = info?.folders ?? [];
  const exportDir = info?.exportDir ?? "";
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

  const toggleList = (v: boolean) => {
    setListOpen(v);
    try {
      localStorage.setItem(LIST_KEY, v ? "open" : "closed");
    } catch {
      /* storage unavailable */
    }
  };

  const probe = media?.probe;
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
          <SidebarHeader icon={<Scissors />} name="Snip" />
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
          <SidebarSection>
            <SidebarItem icon={<SettingsIcon />} active={view === "settings"} onClick={() => setView("settings")}>
              Settings
            </SidebarItem>
          </SidebarSection>
          <SidebarFooter>
            <ThemeSwitch />
          </SidebarFooter>
        </Sidebar>
      }
    >
      {!ready ? (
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
        <SettingsPage info={info} tools={tools} onSave={saveSettings} onRecheck={recheck} onShortcuts={() => setShortcuts(true)} />
      ) : (
        <div className="relative flex min-h-0 flex-1">
          {listVisible && (
            <ClipList
              className={cn(narrow && "absolute inset-y-0 left-0 z-30 shadow-pop")}
              title={listTitle}
              dir={dir}
              entries={entries}
              loading={listLoading}
              error={listError}
              activePath={media?.path ?? null}
              canTrash={dir === exportDir}
              onOpen={(e) => void openFile(e.path)}
              onRefresh={() => void loadList(dir)}
              onCollapse={() => toggleList(false)}
              onRemoved={(p) => setEntries((es) => es.filter((e) => e.path !== p))}
            />
          )}
          <div className="flex min-w-0 flex-1 flex-col">
            <PageHeader
              title={
                <span className="flex items-center gap-2">
                  {!listVisible && (
                    <Tooltip label="Show list">
                      <Button variant="ghost" size="icon-sm" aria-label="Show list" className="-ml-2" onClick={() => toggleList(true)}>
                        <PanelLeftOpen />
                      </Button>
                    </Tooltip>
                  )}
                  <span className="truncate" title={media?.path}>
                    {media?.name ?? "No clip open"}
                  </span>
                </span>
              }
              description={
                headerMeta && (
                  <span className="flex items-center gap-2 tabular">
                    <span className="truncate">{headerMeta}</span>
                    {proxied > 0 && (
                      <Tooltip label="Playing a converted copy; exports read the original file">
                        <Badge>Preview copy</Badge>
                      </Tooltip>
                    )}
                  </span>
                )
              }
              actions={
                <>
                  <Tooltip label="Keyboard shortcuts">
                    <Button variant="ghost" size="icon" aria-label="Keyboard shortcuts" onClick={() => setShortcuts(true)}>
                      <Keyboard />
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
              src={src}
              status={status}
              fps={probe?.video?.fps ?? 30}
              duration={duration}
              sel={sel}
              frames={frames}
              hasMedia={!!media}
              onDuration={onDuration}
              onSel={setSel}
              onVideoError={onVideoError}
              onOpen={() => void pickFile()}
              onCancelProxy={() => void api.cancelProxy()}
              onRetry={() => lastPath && void openFile(lastPath)}
            />
            <ExportBar
              ref={exporter}
              media={media}
              sel={sel}
              prefs={prefs}
              onPrefs={setPrefs}
              tools={tools}
              gpu={info?.settings.gpu ?? true}
              presets={info?.sizePresets ?? []}
              exportDir={exportDir}
              outputDir={info?.settings.outputDir ?? null}
              onExportDir={(dir) => info && saveSettings({ ...info.settings, outputDir: dir }).catch((e) => toast.error(errorText(e)))}
              ready={!!media}
              onExported={onExported}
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
