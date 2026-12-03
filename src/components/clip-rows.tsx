import { ChevronRight, Film, Folder, FolderOpen, MoreHorizontal } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/misc";
import { type ClipEntry, fileUrl, type FolderEntry } from "@/lib/api";
import { renamed, splitName } from "@/lib/names";
import { formatAgo, formatMB, formatTime } from "@/lib/time";
import { cn } from "@/lib/utils";

const INDENT = 16;
const pad = (depth: number) => 8 + depth * INDENT;

export function FolderRow({
  folder,
  top,
  depth,
  open,
  loading,
  cursor,
  onToggle,
}: {
  folder: FolderEntry;
  top: number;
  depth: number;
  open: boolean;
  loading: boolean;
  cursor: boolean;
  onToggle: () => void;
}) {
  return (
    <div
      role="treeitem"
      aria-expanded={open}
      aria-level={depth + 1}
      className={cn("absolute inset-x-0 flex h-8 cursor-pointer items-center gap-1 pr-2 hover:bg-hover", cursor && "bg-hover")}
      style={{ top, paddingLeft: pad(depth) }}
      onClick={onToggle}
      title={folder.path}
    >
      {loading ? <Spinner className="size-3.5" /> : <ChevronRight className={cn("size-3.5 shrink-0 text-fg-muted transition-transform duration-150", open && "rotate-90")} />}
      {open ? <FolderOpen className="size-3.5 shrink-0 text-fg-muted" /> : <Folder className="size-3.5 shrink-0 text-fg-muted" />}
      <span className="min-w-0 flex-1 truncate pl-1 text-sm">{folder.name}</span>
      {folder.clips !== null && <span className="shrink-0 text-2xs text-fg-faint tabular">{folder.clips}</span>}
    </div>
  );
}

export function NoteRow({ top, depth, text }: { top: number; depth: number; text: string }) {
  return (
    <div className="absolute inset-x-0 flex h-8 items-center pr-2 text-xs text-fg-faint" style={{ top, paddingLeft: pad(depth) + 20 }}>
      {text}
    </div>
  );
}

/** The name as a field: the stem is selected, the extension stays. Enter and blur commit, Esc cancels. */
function NameEdit({ name, onCommit, onCancel }: { name: string; onCommit: (name: string) => Promise<void>; onCancel: () => void }) {
  const { stem, ext } = splitName(name);
  const [value, setValue] = useState(stem);
  const input = useRef<HTMLInputElement>(null);
  const done = useRef(false);
  const check = renamed(name, value);
  const problem = value !== stem && "problem" in check ? check.problem : null;
  useEffect(() => {
    // After the menu that started this has let go of focus.
    const f = requestAnimationFrame(() => {
      input.current?.focus();
      input.current?.select();
    });
    return () => cancelAnimationFrame(f);
  }, []);
  const commit = (keepOpen: boolean) => {
    if (done.current) return;
    if (value === stem) return void ((done.current = true), onCancel());
    if ("problem" in check) {
      toast.error(check.problem);
      if (!keepOpen) {
        done.current = true;
        onCancel();
      }
      return;
    }
    done.current = true;
    void onCommit(check.name);
  };
  return (
    <span className="flex min-w-0 items-center" onClick={(ev) => ev.stopPropagation()}>
      <input
        ref={input}
        value={value}
        spellCheck={false}
        autoComplete="off"
        aria-label="Name"
        aria-invalid={!!problem}
        title={problem ?? undefined}
        className={cn("h-6 min-w-0 flex-1 rounded-sm border bg-raised px-1 text-sm text-fg focus:outline-none", problem ? "border-danger" : "border-accent")}
        onChange={(ev) => setValue(ev.target.value)}
        onBlur={() => commit(false)}
        onKeyDown={(ev) => {
          ev.stopPropagation();
          if (ev.key === "Enter") {
            ev.preventDefault();
            commit(true);
          } else if (ev.key === "Escape") {
            ev.preventDefault();
            done.current = true;
            onCancel();
          }
        }}
      />
      {ext && <span className="shrink-0 pl-0.5 text-sm text-fg-faint">{ext}</span>}
    </span>
  );
}

export function ClipRow({
  entry: e,
  top,
  depth,
  active,
  selected,
  cursor,
  useCreated,
  editing,
  onOpen,
  onMenu,
  onRename,
  onEditEnd,
}: {
  entry: ClipEntry;
  top: number;
  depth: number;
  active: boolean;
  selected: boolean;
  cursor: boolean;
  useCreated: boolean;
  editing: boolean;
  onOpen: (e: ClipEntry, ev: React.MouseEvent) => void;
  /** The menu for this clip, opened at a point or under the three dots. */
  onMenu: (e: ClipEntry, at: { x: number; y: number; align: "start" | "end" }) => void;
  onRename: (e: ClipEntry, name: string) => Promise<void>;
  onEditEnd: () => void;
}) {
  const meta = e.meta;
  const length = meta && meta.duration > 0 ? formatTime(meta.duration, 0) : null;
  const details = e.folder ? [e.folder, length].filter(Boolean).join(" · ") : [length, formatMB(e.size), formatAgo(useCreated ? e.created : e.modified)].filter(Boolean).join(" · ");
  return (
    <div
      role="treeitem"
      aria-level={depth + 1}
      aria-selected={selected || active}
      className={cn(
        "group absolute inset-x-0 flex h-12 cursor-pointer items-center gap-2 pr-2 hover:bg-hover",
        cursor && "bg-hover",
        active && "bg-active hover:bg-active",
        selected && "bg-accent-subtle hover:bg-accent-subtle",
      )}
      style={{ top, paddingLeft: pad(depth) }}
      onClick={(ev) => onOpen(e, ev)}
      onContextMenu={(ev) => {
        ev.preventDefault();
        onMenu(e, { x: ev.clientX, y: ev.clientY, align: "start" });
      }}
      title={e.path}
    >
      {selected && <span className="absolute inset-y-0 left-0 w-0.5 bg-accent" />}
      <div className="relative h-9 w-16 shrink-0 overflow-hidden rounded-sm bg-raised">
        {e.thumb ? (
          <img src={fileUrl(e.thumb)} alt="" loading="lazy" draggable={false} className="size-full object-cover" />
        ) : meta?.error ? (
          <Film className="absolute inset-0 m-auto size-3.5 text-fg-faint" />
        ) : null}
      </div>
      <div className="flex min-w-0 flex-1 flex-col">
        {editing ? <NameEdit name={e.name} onCommit={(name) => onRename(e, name)} onCancel={onEditEnd} /> : <span className="truncate text-sm text-fg">{e.name}</span>}
        <span className="truncate text-2xs text-fg-faint tabular">{meta?.error ? "Unreadable" : details}</span>
      </div>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label="More"
        className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
        onClick={(ev) => {
          ev.stopPropagation();
          const r = ev.currentTarget.getBoundingClientRect();
          onMenu(e, { x: r.right, y: r.bottom, align: "end" });
        }}
      >
        <MoreHorizontal />
      </Button>
    </div>
  );
}
