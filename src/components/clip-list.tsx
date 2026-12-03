import { listen } from "@tauri-apps/api/event";
import { ArrowDown, ArrowUp, ChevronDown, Film, FolderOpen, PanelLeftClose, RefreshCw, Search } from "lucide-react";
import { type Ref, useEffect, useImperativeHandle, useMemo, useRef, useState } from "react";
import { toast } from "sonner";
import { ClipRow, FolderRow, NoteRow } from "@/components/clip-rows";
import { EmptyState } from "@/components/shell";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuCheckboxItem, DropdownMenuContent, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { InputGroup } from "@/components/ui/input";
import { Spinner } from "@/components/ui/misc";
import { Kbd } from "@/components/ui/misc";
import { Tooltip } from "@/components/ui/tooltip";
import { api, type ClipEntry, type ClipSort, errorText, type ExportSettings, type Listing, type PlanPreview, type Settings, type SortKey, type ToolsStatus } from "@/lib/api";
import { firstRowAt, flatten, resortByLength, type Row, rowHeight, type TreeNode } from "@/lib/clip-tree";
import { filesOptions } from "@/lib/export-prefs";
import * as sel from "@/lib/selection";
import { formatMB } from "@/lib/time";
import { cn } from "@/lib/utils";

const OVERSCAN = 8;
/** Larger selections skip the per-file plan; the summary then shows the goal only. */
const PLAN_LIMIT = 24;

export interface ClipListHandle {
  focusFilter(): void;
  /** Open the next (1) or previous (-1) clip of the list. */
  step(delta: 1 | -1): void;
  refresh(): void;
  openSort(): void;
  toggleDirection(): void;
}
const DEFAULT_SORT: ClipSort = { key: "modified", desc: true };

const SORTS: { key: SortKey; label: string; short: string }[] = [
  { key: "modified", label: "Date modified", short: "Modified" },
  { key: "created", label: "Date created", short: "Created" },
  { key: "name", label: "Name", short: "Name" },
  { key: "size", label: "Size", short: "Size" },
  { key: "length", label: "Length", short: "Length" },
];

const toNode = (l: Listing | null): TreeNode => ({ folders: l?.folders ?? [], clips: l?.clips ?? [], status: "ready" });

export function ClipList({
  ref,
  title,
  dir,
  reloadKey,
  settings,
  activePath,
  canTrash,
  className,
  hidden,
  selection,
  exportSettings,
  tools,
  gpu,
  onSelection,
  onExportFiles,
  onOpen,
  onCollapse,
}: {
  ref: Ref<ClipListHandle>;
  title: string;
  dir: string | null;
  /** Changes when the list should be read again. */
  reloadKey: number;
  settings: Settings | null;
  activePath: string | null;
  canTrash: boolean;
  className?: string;
  hidden: boolean;
  selection: sel.Selection;
  exportSettings: ExportSettings;
  tools: ToolsStatus | null;
  gpu: boolean;
  onSelection: (s: sel.Selection) => void;
  onExportFiles: (paths: string[]) => void;
  onOpen: (e: ClipEntry) => void;
  onCollapse: () => void;
}) {
  const [sortChoice, setSortChoice] = useState<ClipSort | null>(null);
  const sort = sortChoice ?? settings?.clipSort ?? DEFAULT_SORT;
  const sortRef = useRef(sort);
  sortRef.current = sort;
  const saved = useRef<Record<string, string[]> | null>(null);
  if (!saved.current && settings) saved.current = { ...settings.expanded };

  const [nodes, setNodes] = useState<Record<string, TreeNode>>({});
  const nodesRef = useRef(nodes);
  nodesRef.current = nodes;
  const [expanded, setExpandedState] = useState<ReadonlySet<string>>(new Set());
  const expandedRef = useRef<ReadonlySet<string>>(expanded);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [results, setResults] = useState<ClipEntry[] | null>(null);
  const [cursor, setCursor] = useState<string | null>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [height, setHeight] = useState(600);
  const dirRef = useRef(dir);
  dirRef.current = dir;
  const loadToken = useRef(0);
  const [tick, setTick] = useState(0);
  const filterInput = useRef<HTMLInputElement>(null);
  const [sortOpen, setSortOpen] = useState(false);
  const [plans, setPlans] = useState<PlanPreview[] | null>(null);

  const setExpanded = (s: ReadonlySet<string>) => {
    expandedRef.current = s;
    setExpandedState(s);
  };

  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setHeight(el.clientHeight));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // ---------- persistence ----------

  const persistTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const persist = (s: ReadonlySet<string>, sortNow: ClipSort) => {
    const d = dirRef.current;
    if (!d) return;
    const list = [...s];
    if (saved.current) saved.current[d] = list;
    clearTimeout(persistTimer.current);
    persistTimer.current = setTimeout(() => void api.saveListState(d, list, sortNow).catch(() => {}), 300);
  };

  // ---------- loading ----------

  useEffect(() => {
    // A new location: start from its remembered folders.
    nodesRef.current = {};
    setNodes({});
    setResults(null);
    setFilter("");
    setCursor(null);
    setExpanded(new Set(dir ? (saved.current?.[dir] ?? []) : []));
    scroller.current?.scrollTo({ top: 0 });
  }, [dir]);

  useEffect(() => {
    if (!dir) return;
    const token = ++loadToken.current;
    const fresh = Object.keys(nodesRef.current).length === 0;
    setError(null);
    if (fresh) setLoading(true);
    (async () => {
      const root = await api.listFolder(dir, sort, true);
      const open = [...expandedRef.current];
      const kids = await Promise.all(open.map((p) => api.listFolder(p, sort, false).then((l) => [p, l] as const, () => [p, null] as const)));
      if (token !== loadToken.current) return;
      const next: Record<string, TreeNode> = { [dir]: toNode(root) };
      for (const [p, l] of kids) next[p] = toNode(l);
      setNodes(next);
      const alive = kids.filter(([, l]) => l).map(([p]) => p);
      if (alive.length !== open.length) setExpanded(new Set(alive));
    })()
      .catch((e) => {
        if (token !== loadToken.current) return;
        setNodes({});
        setError(errorText(e));
      })
      .finally(() => {
        if (token === loadToken.current) setLoading(false);
      });
  }, [dir, reloadKey, tick, sort]);

  // ---------- search ----------

  useEffect(() => {
    const q = filter.trim();
    if (!dir || !q) {
      setResults(null);
      return;
    }
    const d = dir;
    let stale = false;
    const t = setTimeout(() => {
      api.searchFolder(d, q, sort).then(
        (r) => !stale && setResults(r),
        (e) => {
          if (stale) return;
          setResults([]);
          toast.error(errorText(e));
        },
      );
    }, 250);
    return () => {
      stale = true;
      clearTimeout(t);
    };
  }, [dir, filter, sort, reloadKey, tick]);

  // ---------- thumbnails and durations arrive in batches ----------

  useEffect(() => {
    const pending = new Map<string, ClipEntry>();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const flush = () => {
      timer = undefined;
      const upd = new Map(pending);
      pending.clear();
      const patch = (clips: ClipEntry[]) => (clips.some((c) => upd.has(c.path)) ? clips.map((c) => (upd.has(c.path) ? { ...upd.get(c.path)!, folder: c.folder } : c)) : clips);
      setNodes((n) => {
        let changed = false;
        const out = { ...n };
        for (const [k, node] of Object.entries(n)) {
          const clips = patch(node.clips);
          if (clips !== node.clips) {
            out[k] = { ...node, clips: resortByLength(clips, sortRef.current) };
            changed = true;
          }
        }
        return changed ? out : n;
      });
      setResults((r) => (r ? patch(r) : r));
    };
    const un = listen<ClipEntry>("clip-meta", ({ payload }) => {
      pending.set(payload.path, payload);
      timer ??= setTimeout(flush, 100);
    });
    return () => {
      clearTimeout(timer);
      void un.then((f) => f());
    };
  }, []);

  // ---------- rows ----------

  const rows: Row[] = useMemo(() => {
    if (results) return results.map((entry): Row => ({ kind: "clip", key: entry.path, entry, depth: 0, parent: "" }));
    return dir ? flatten(dir, nodes, expanded) : [];
  }, [results, dir, nodes, expanded]);
  const tops = useMemo(() => {
    const t: number[] = [];
    let y = 0;
    for (const r of rows) {
      t.push(y);
      y += rowHeight(r);
    }
    t.push(y);
    return t;
  }, [rows]);
  const total = tops[tops.length - 1] ?? 0;
  const first = Math.max(0, firstRowAt(tops, scrollTop) - OVERSCAN);
  const last = Math.min(rows.length, firstRowAt(tops, scrollTop + height) + OVERSCAN + 1);

  const root = dir ? nodes[dir] : undefined;
  const clipCount = results ? results.length : (root?.clips.length ?? 0);

  // ---------- selection ----------

  const visibleClips = useMemo(() => rows.flatMap((r) => (r.kind === "clip" ? [r.entry] : [])), [rows]);
  const picked = sel.count(selection);
  const pickedPaths = sel.paths(selection);
  const pickedKey = pickedPaths.join("\n");
  const goal = exportSettings.goal;
  useEffect(() => {
    setPlans(null);
    if (picked === 0 || picked > PLAN_LIMIT || goal.kind === "copy") return;
    let stale = false;
    const t = setTimeout(() => {
      api.planFiles(pickedKey.split("\n"), filesOptions(exportSettings, { copy: false, tools }, gpu)).then(
        (p) => !stale && setPlans(p),
        () => {},
      );
    }, 300);
    return () => {
      stale = true;
      clearTimeout(t);
    };
    // biome-ignore lint/correctness/useExhaustiveDependencies: pickedKey stands for the selection
  }, [pickedKey, exportSettings, gpu, tools]);
  const summary = sel.batchSummary(picked, goal, plans);

  // ---------- actions ----------

  const toggle = (path: string) => {
    const next = new Set(expandedRef.current);
    if (next.has(path)) {
      next.delete(path);
    } else {
      next.add(path);
      if (!nodesRef.current[path]) {
        const d = dirRef.current;
        setNodes((n) => ({ ...n, [path]: { folders: [], clips: [], status: "loading" } }));
        api.listFolder(path, sortRef.current, false).then(
          (l) => dirRef.current === d && setNodes((n) => ({ ...n, [path]: toNode(l) })),
          () => dirRef.current === d && setNodes((n) => ({ ...n, [path]: toNode(null) })),
        );
      }
    }
    setExpanded(next);
    persist(next, sortRef.current);
  };

  const chooseSort = (s: ClipSort) => {
    setSortChoice(s);
    persist(expandedRef.current, s);
  };

  const removeClip = (path: string) => {
    setNodes((n) => Object.fromEntries(Object.entries(n).map(([k, v]) => [k, { ...v, clips: v.clips.filter((c) => c.path !== path) }])));
    setResults((r) => r && r.filter((c) => c.path !== path));
  };

  const pick = (entry: ClipEntry, ev: React.MouseEvent) => {
    if (ev.ctrlKey || ev.metaKey) onSelection(sel.toggle(selection, entry));
    else if (ev.shiftKey) onSelection(sel.range(selection, visibleClips, entry.path));
    else {
      onSelection(sel.anchorAt(selection, entry.path));
      onOpen(entry);
    }
  };

  const moveTo = (i: number) => {
    const r = rows[i];
    const el = scroller.current;
    if (!r || !el) return;
    setCursor(r.key);
    const top = tops[i];
    const bottom = top + rowHeight(r);
    if (top < el.scrollTop) el.scrollTop = top;
    else if (bottom > el.scrollTop + el.clientHeight) el.scrollTop = bottom - el.clientHeight;
  };

  useImperativeHandle(
    ref,
    () => ({
      focusFilter: () => {
        filterInput.current?.focus();
        filterInput.current?.select();
      },
      step: (delta) => {
        const clips = rows.filter((r) => r.kind === "clip");
        const at = clips.findIndex((r) => r.kind === "clip" && r.entry.path === activePath);
        const next = at < 0 ? clips[delta > 0 ? 0 : clips.length - 1] : clips[at + delta];
        if (next?.kind !== "clip") return;
        moveTo(rows.indexOf(next));
        onOpen(next.entry);
      },
      refresh: () => setTick((t) => t + 1),
      openSort: () => setSortOpen(true),
      toggleDirection: () => chooseSort({ ...sortRef.current, desc: !sortRef.current.desc }),
    }),
    // biome-ignore lint/correctness/useExhaustiveDependencies: moveTo and chooseSort only read refs and rows
    [rows, activePath, onOpen],
  );

  const onKeyDown = (k: React.KeyboardEvent) => {
    const at = rows.findIndex((r) => r.key === cursor);
    const row = rows[at];
    const step = (from: number, dir: 1 | -1) => {
      for (let i = from + dir; i >= 0 && i < rows.length; i += dir) if (rows[i].kind !== "note") return i;
      return from;
    };
    // Ctrl/Cmd/Alt chords belong to the app; Ctrl+A and Ctrl+C are the list's own.
    const chord = k.ctrlKey || k.metaKey || k.altKey;
    if (chord && !(k.key === "a" || k.key === "c" || k.key === "Delete" || k.key === "Enter")) return;
    let handled = true;
    switch (chord ? `chord:${k.key}` : k.key) {
      case "chord:a":
        if (k.altKey || k.shiftKey) return;
        onSelection(sel.selectAll(selection, visibleClips));
        break;
      case "chord:c":
        if (k.altKey || k.shiftKey) return;
        {
          const files = selection.items.size > 0 ? sel.paths(selection) : row?.kind === "clip" ? [row.entry.path] : [];
          if (files.length === 0) return;
          api.copyFiles(files).then(() => toast.success(files.length > 1 ? "Copied files to clipboard" : "Copied to clipboard"), (e) => toast.error(errorText(e)));
        }
        break;
      case "chord:Delete":
        if (k.altKey || k.shiftKey || !canTrash || row?.kind !== "clip") return;
        api.trashFile(row.entry.path).then(
          () => {
            removeClip(row.entry.path);
            toast.success("Moved to the trash");
          },
          (e) => toast.error(errorText(e)),
        );
        break;
      case "chord:Enter":
        if (!k.shiftKey || k.altKey || row?.kind !== "clip") return;
        void api.reveal(row.entry.path).catch((e) => toast.error(errorText(e)));
        break;
      case "x":
      case "X":
        if (row?.kind === "clip") onSelection(sel.toggle(selection, row.entry));
        break;
      case "Escape":
        if (picked > 0) onSelection(sel.clear());
        else (k.currentTarget as HTMLElement).blur();
        break;
      case "Home":
        moveTo(step(-1, 1));
        break;
      case "End":
        moveTo(step(rows.length, -1));
        break;
      case "ArrowDown":
        moveTo(at < 0 ? step(-1, 1) : step(at, 1));
        break;
      case "ArrowUp":
        moveTo(at < 0 ? step(-1, 1) : step(at, -1));
        break;
      // Left and right belong to folders; on a clip row they reach the player and seek.
      case "ArrowRight":
        if (row?.kind !== "folder" || k.shiftKey) {
          handled = false;
        } else if (!row.open) toggle(row.folder.path);
        else if (rows[at + 1]?.depth > row.depth) moveTo(step(at, 1));
        break;
      case "ArrowLeft":
        if (row?.kind !== "folder" || k.shiftKey) {
          handled = false;
        } else if (row.open) toggle(row.folder.path);
        else if (row.parent !== dir) {
          const p = rows.findIndex((r) => r.kind === "folder" && r.folder.path === row.parent);
          if (p >= 0) moveTo(p);
        }
        break;
      case "Enter":
        if (row?.kind === "clip") onOpen(row.entry);
        else if (row?.kind === "folder") toggle(row.folder.path);
        break;
      default:
        handled = false;
    }
    if (handled) {
      k.preventDefault();
      k.stopPropagation();
    }
  };

  const useCreated = sort.key === "created";
  const sortLabel = SORTS.find((s) => s.key === sort.key)?.short ?? "";
  const searching = filter.trim() !== "";

  return (
    <div className={cn("flex min-h-0 w-72 shrink-0 flex-col border-r border-line bg-panel", className)} style={hidden ? { display: "none" } : undefined}>
      <div className="flex h-11 shrink-0 items-center gap-2 border-b border-line pr-2 pl-3">
        <div className="flex min-w-0 flex-1 items-baseline gap-2">
          <h2 className="truncate text-sm font-semibold" title={dir ?? undefined}>
            {title}
          </h2>
          <span className="shrink-0 text-xs text-fg-muted tabular">
            {loading || !root ? "" : results ? `${clipCount} ${clipCount === 1 ? "match" : "matches"}` : `${clipCount} ${clipCount === 1 ? "clip" : "clips"}`}
          </span>
        </div>
        <Tooltip label={<>Refresh <Kbd>F5</Kbd></>}>
          <Button variant="ghost" size="icon-sm" aria-label="Refresh" disabled={!dir} onClick={() => setTick((t) => t + 1)}>
            <RefreshCw />
          </Button>
        </Tooltip>
        <Tooltip label={<>Hide list <Kbd>Ctrl</Kbd> <Kbd>B</Kbd></>}>
          <Button variant="ghost" size="icon-sm" aria-label="Hide list" onClick={onCollapse}>
            <PanelLeftClose />
          </Button>
        </Tooltip>
      </div>
      <div className="flex shrink-0 items-center gap-1 p-2">
        <InputGroup
          className="min-w-0 flex-1"
          icon={<Search />}
          placeholder="Filter (Ctrl+F)"
          ref={filterInput}
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown" && rows.length) {
              e.preventDefault();
              scroller.current?.focus();
              moveTo(0);
            } else if (e.key === "Escape") {
              e.stopPropagation();
              setFilter("");
              e.currentTarget.blur();
            }
          }}
          aria-label="Filter clips"
        />
        <DropdownMenu open={sortOpen} onOpenChange={setSortOpen}>
          <Tooltip label={<>Sort by <Kbd>Ctrl</Kbd> <Kbd>Shift</Kbd> <Kbd>L</Kbd></>}>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" className="w-24 justify-between px-2" aria-label="Sort by">
                {sortLabel}
                <ChevronDown />
              </Button>
            </DropdownMenuTrigger>
          </Tooltip>
          <DropdownMenuContent align="end">
            {SORTS.map((s) => (
              <DropdownMenuCheckboxItem key={s.key} checked={sort.key === s.key} onSelect={() => chooseSort({ key: s.key, desc: s.key === "name" ? false : true })}>
                {s.label}
              </DropdownMenuCheckboxItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
        <Tooltip label={<>{sort.desc ? "Descending" : "Ascending"} <Kbd>Ctrl</Kbd> <Kbd>Shift</Kbd> <Kbd>D</Kbd></>}>
          <Button variant="ghost" size="icon" aria-label={sort.desc ? "Descending" : "Ascending"} onClick={() => chooseSort({ ...sort, desc: !sort.desc })}>
            {sort.desc ? <ArrowDown /> : <ArrowUp />}
          </Button>
        </Tooltip>
      </div>
      <div
        ref={scroller}
        role="tree"
        aria-multiselectable
        tabIndex={0}
        className="min-h-0 flex-1 overflow-y-auto outline-none"
        onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}
        onKeyDown={onKeyDown}
      >
        {loading ? (
          <div className="flex h-24 items-center justify-center">
            <Spinner />
          </div>
        ) : error ? (
          <EmptyState icon={<FolderOpen />} title="Can't read this folder" description={error} />
        ) : !dir ? (
          <EmptyState icon={<FolderOpen />} title="No folder" />
        ) : searching && !results ? (
          <div className="flex h-24 items-center justify-center">
            <Spinner />
          </div>
        ) : rows.length === 0 ? (
          <EmptyState icon={<Film />} title={searching ? "No matches" : "No videos"} />
        ) : (
          <div className="relative" style={{ height: total }}>
            {rows.slice(first, last).map((r, i) => {
              const top = tops[first + i];
              if (r.kind === "folder") return <FolderRow key={r.key} folder={r.folder} top={top} depth={r.depth} open={r.open} loading={r.loading} cursor={r.key === cursor} onToggle={() => { setCursor(r.key); toggle(r.folder.path); }} />;
              if (r.kind === "note") return <NoteRow key={r.key} top={top} depth={r.depth} text={r.text} />;
              return (
                <ClipRow
                  key={r.key}
                  entry={r.entry}
                  top={top}
                  depth={r.depth}
                  active={r.entry.path === activePath}
                  selected={selection.items.has(r.entry.path)}
                  cursor={r.key === cursor}
                  useCreated={useCreated}
                  canTrash={canTrash}
                  onOpen={(e, ev) => {
                    setCursor(r.key);
                    pick(e, ev);
                  }}
                  onRemoved={removeClip}
                />
              );
            })}
          </div>
        )}
      </div>
      {picked > 0 && (
        <div className="flex shrink-0 flex-col gap-1 border-t border-line p-2">
          <div className="flex h-7 items-center gap-2">
            <span className="min-w-0 flex-1 truncate text-sm text-fg tabular">
              {picked} selected · {formatMB(sel.totalSize(selection))}
            </span>
            <Tooltip label={<>Clear selection <Kbd>Esc</Kbd></>}>
              <Button variant="ghost" size="sm" onClick={() => onSelection(sel.clear())}>
                Clear
              </Button>
            </Tooltip>
            <Tooltip label={<>Export each file <Kbd>Ctrl</Kbd> <Kbd>Shift</Kbd> <Kbd>B</Kbd></>}>
              <Button variant="primary" size="sm" onClick={() => onExportFiles(pickedPaths)}>
                Export
              </Button>
            </Tooltip>
          </div>
          <span className="truncate text-2xs text-fg-muted tabular" title={summary}>
            {summary}
          </span>
        </div>
      )}
    </div>
  );
}
