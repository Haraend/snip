import { Clipboard, Film, FolderOpen, MoreHorizontal, PanelLeftClose, RefreshCw, Search, Trash2 } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { toast } from "sonner";
import { EmptyState } from "@/components/shell";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { InputGroup } from "@/components/ui/input";
import { Spinner } from "@/components/ui/misc";
import { Tooltip } from "@/components/ui/tooltip";
import { api, type ClipEntry, errorText, fileUrl } from "@/lib/api";
import { formatAgo, formatMB, formatTime } from "@/lib/time";
import { cn } from "@/lib/utils";

const ROW_H = 48;
const OVERSCAN = 8;

export function ClipList({
  title,
  dir,
  entries,
  loading,
  error,
  activePath,
  canTrash,
  className,
  onOpen,
  onRefresh,
  onCollapse,
  onRemoved,
}: {
  title: string;
  dir: string | null;
  entries: ClipEntry[];
  loading: boolean;
  error: string | null;
  activePath: string | null;
  canTrash: boolean;
  className?: string;
  onOpen: (e: ClipEntry) => void;
  onRefresh: () => void;
  onCollapse: () => void;
  onRemoved: (path: string) => void;
}) {
  const [filter, setFilter] = useState("");
  const scroller = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [height, setHeight] = useState(600);

  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setHeight(el.clientHeight));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  useEffect(() => {
    setFilter("");
    scroller.current?.scrollTo({ top: 0 });
  }, [dir]);

  const shown = useMemo(() => {
    const q = filter.trim().toLowerCase();
    return q ? entries.filter((e) => e.name.toLowerCase().includes(q)) : entries;
  }, [entries, filter]);

  const first = Math.max(0, Math.floor(scrollTop / ROW_H) - OVERSCAN);
  const last = Math.min(shown.length, Math.ceil((scrollTop + height) / ROW_H) + OVERSCAN);

  return (
    <div className={cn("flex min-h-0 w-72 shrink-0 flex-col border-r border-line bg-panel", className)}>
      <div className="flex h-11 shrink-0 items-center gap-2 border-b border-line pr-2 pl-3">
        <div className="flex min-w-0 flex-1 items-baseline gap-2">
          <h2 className="truncate text-sm font-semibold" title={dir ?? undefined}>
            {title}
          </h2>
          <span className="shrink-0 text-xs text-fg-muted tabular">{loading ? "" : entries.length === 1 ? "1 clip" : `${entries.length} clips`}</span>
        </div>
        <Tooltip label="Refresh">
          <Button variant="ghost" size="icon-sm" aria-label="Refresh" disabled={!dir} onClick={onRefresh}>
            <RefreshCw />
          </Button>
        </Tooltip>
        <Tooltip label="Hide list">
          <Button variant="ghost" size="icon-sm" aria-label="Hide list" onClick={onCollapse}>
            <PanelLeftClose />
          </Button>
        </Tooltip>
      </div>
      <div className="shrink-0 p-2">
        <InputGroup icon={<Search />} placeholder="Filter" value={filter} onChange={(e) => setFilter(e.target.value)} aria-label="Filter clips" />
      </div>
      <div ref={scroller} className="min-h-0 flex-1 overflow-y-auto" onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}>
        {loading ? (
          <div className="flex h-24 items-center justify-center">
            <Spinner />
          </div>
        ) : error ? (
          <EmptyState icon={<FolderOpen />} title="Can't read this folder" description={error} />
        ) : !dir ? (
          <EmptyState icon={<FolderOpen />} title="No folder" description="Add a folder in the sidebar to list its clips." />
        ) : shown.length === 0 ? (
          <EmptyState icon={<Film />} title={filter ? "No matches" : "No videos here"} description={filter ? undefined : "Video files in this folder show up here."} />
        ) : (
          <div className="relative" style={{ height: shown.length * ROW_H }}>
            {shown.slice(first, last).map((e, i) => (
              <Row key={e.path} entry={e} top={(first + i) * ROW_H} active={e.path === activePath} canTrash={canTrash} onOpen={onOpen} onRemoved={onRemoved} />
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

function Row({
  entry: e,
  top,
  active,
  canTrash,
  onOpen,
  onRemoved,
}: {
  entry: ClipEntry;
  top: number;
  active: boolean;
  canTrash: boolean;
  onOpen: (e: ClipEntry) => void;
  onRemoved: (path: string) => void;
}) {
  const meta = e.meta;
  const details = [meta && meta.duration > 0 ? formatTime(meta.duration, 0) : null, formatMB(e.size), formatAgo(e.modified)].filter(Boolean).join(" · ");
  const act = (f: () => Promise<void>, ok?: string) => () => {
    f()
      .then(() => ok && toast.success(ok))
      .catch((err) => toast.error(errorText(err)));
  };
  return (
    <div
      role="button"
      tabIndex={0}
      className={cn(
        "group absolute inset-x-0 flex h-12 cursor-pointer items-center gap-2 px-2 hover:bg-hover",
        active && "bg-active hover:bg-active",
      )}
      style={{ top }}
      onClick={() => onOpen(e)}
      onKeyDown={(k) => k.key === "Enter" && onOpen(e)}
      title={e.path}
    >
      <div className="relative h-9 w-16 shrink-0 overflow-hidden rounded-sm bg-raised">
        {e.thumb ? (
          <img src={fileUrl(e.thumb)} alt="" loading="lazy" draggable={false} className="size-full object-cover" />
        ) : meta?.error ? (
          <Film className="absolute inset-0 m-auto size-3.5 text-fg-faint" />
        ) : null}
      </div>
      <div className="flex min-w-0 flex-1 flex-col">
        <span className={cn("truncate text-sm", active ? "text-fg" : "text-fg")}>{e.name}</span>
        <span className="truncate text-2xs text-fg-faint tabular">{meta?.error ? "Unreadable" : details}</span>
      </div>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="More"
            className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100 data-[state=open]:opacity-100"
            onClick={(ev) => ev.stopPropagation()}
          >
            <MoreHorizontal />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" onClick={(ev) => ev.stopPropagation()}>
          <DropdownMenuItem onSelect={act(() => api.copyFile(e.path), "Copied to the clipboard")}>
            <Clipboard />
            Copy file
          </DropdownMenuItem>
          <DropdownMenuItem onSelect={act(() => api.reveal(e.path))}>
            <FolderOpen />
            Show in folder
          </DropdownMenuItem>
          {canTrash && (
            <>
              <DropdownMenuSeparator />
              <DropdownMenuItem danger onSelect={act(() => api.trashFile(e.path).then(() => onRemoved(e.path)), "Moved to the trash")}>
                <Trash2 />
                Move to trash
              </DropdownMenuItem>
            </>
          )}
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}
