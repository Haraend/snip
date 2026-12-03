import { ChevronRight, Clipboard, Film, Folder, FolderOpen, MoreHorizontal, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Spinner } from "@/components/ui/misc";
import { api, type ClipEntry, errorText, fileUrl, type FolderEntry } from "@/lib/api";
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

export function ClipRow({
  entry: e,
  top,
  depth,
  active,
  selected,
  cursor,
  useCreated,
  canTrash,
  onOpen,
  onRemoved,
}: {
  entry: ClipEntry;
  top: number;
  depth: number;
  active: boolean;
  selected: boolean;
  cursor: boolean;
  useCreated: boolean;
  canTrash: boolean;
  onOpen: (e: ClipEntry, ev: React.MouseEvent) => void;
  onRemoved: (path: string) => void;
}) {
  const meta = e.meta;
  const length = meta && meta.duration > 0 ? formatTime(meta.duration, 0) : null;
  const details = e.folder ? [e.folder, length].filter(Boolean).join(" · ") : [length, formatMB(e.size), formatAgo(useCreated ? e.created : e.modified)].filter(Boolean).join(" · ");
  const act = (f: () => Promise<void>, ok?: string) => () => {
    f()
      .then(() => ok && toast.success(ok))
      .catch((err) => toast.error(errorText(err)));
  };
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
        <span className="truncate text-sm text-fg">{e.name}</span>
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
