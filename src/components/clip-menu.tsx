import { Clipboard, ExternalLink, Folder, FolderInput, FolderOpen, ListEnd, ListPlus, Pencil, Play, Trash2 } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuShortcut, DropdownMenuSub, DropdownMenuSubContent, DropdownMenuSubTrigger, DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import type { ClipEntry } from "@/lib/api";
import { type ClipMenu as Model, type Destination, type ItemId, type MenuItem, trashQuestion } from "@/lib/clip-menu";
import { parentOf } from "@/lib/names";
import { MOVE_HERE } from "@/lib/reasons";

const mod = navigator.userAgent.includes("Mac") ? "⌘" : "Ctrl";
export const keyText = (keys: string[]) => keys.map((k) => (k === "Mod" ? mod : k)).join("+");

const ICONS: Record<ItemId, ReactNode> = {
  open: <Play />,
  player: <ExternalLink />,
  reel: <ListPlus />,
  queue: <ListEnd />,
  rename: <Pencil />,
  copyFile: <Clipboard />,
  copyPath: <Clipboard />,
  reveal: <FolderOpen />,
  move: <FolderInput />,
  trash: <Trash2 />,
};

/** Where the menu opens: at the pointer, or under a button. */
export interface MenuAt {
  x: number;
  y: number;
  align: "start" | "end";
  targets: ClipEntry[];
  /** Open with the move list showing. */
  move?: boolean;
}

/** `choose` is null for "Choose folder…". */
export interface MenuActions {
  act: (id: ItemId, targets: ClipEntry[]) => void;
  moveTo: (targets: ClipEntry[], dir: string | null) => void;
}

const row = "data-[disabled]:pointer-events-auto";

function Entry({ item, onSelect }: { item: MenuItem; onSelect: () => void }) {
  return (
    <DropdownMenuItem danger={item.danger} disabled={!!item.why} title={item.why ?? undefined} className={row} onSelect={onSelect}>
      {ICONS[item.id]}
      <span className="min-w-0 flex-1 truncate">{item.label}</span>
      {item.why ? <span className="ml-4 truncate text-2xs text-fg-faint">{item.why}</span> : item.keys && <DropdownMenuShortcut>{keyText(item.keys)}</DropdownMenuShortcut>}
    </DropdownMenuItem>
  );
}

/** One menu for a right-click, the three dots and the keyboard: the model says what it holds, `at` where it opens. */
export function ClipMenu({ at, model, places, actions, onClose, onClosed }: { at: MenuAt | null; model: Model | null; places: Destination[]; actions: MenuActions; onClose: () => void; onClosed: () => void }) {
  return (
    <DropdownMenu open={!!at} onOpenChange={(o) => !o && onClose()}>
      <DropdownMenuTrigger asChild>
        <span aria-hidden className="pointer-events-none fixed size-0" style={{ left: at?.x ?? 0, top: at?.y ?? 0 }} />
      </DropdownMenuTrigger>
      {at && model && (
        <DropdownMenuContent align={at.align} className="min-w-56" onCloseAutoFocus={(e) => {
            e.preventDefault();
            onClosed();
          }} onContextMenu={(e) => e.preventDefault()}>
          {model.header && <div className="px-2 py-1 text-xs text-fg-muted tabular">{model.header}</div>}
          {model.groups.map((g, i) => (
            <div key={g[0].id}>
              {(i > 0 || model.header) && <DropdownMenuSeparator className="my-2" />}
              {g.map((item) =>
                item.id === "move" ? (
                  <MoveEntry key={item.id} item={item} at={at} places={places} actions={actions} />
                ) : (
                  <Entry key={item.id} item={item} onSelect={() => actions.act(item.id, at.targets)} />
                ),
              )}
            </div>
          ))}
        </DropdownMenuContent>
      )}
    </DropdownMenu>
  );
}

function MoveEntry({ item, at, places, actions }: { item: MenuItem; at: MenuAt; places: Destination[]; actions: MenuActions }) {
  const [open, setOpen] = useState(false);
  // Once the menu has taken focus.
  useEffect(() => {
    if (!at.move) return;
    const f = requestAnimationFrame(() => setOpen(true));
    return () => cancelAnimationFrame(f);
  }, [at.move]);
  const from = new Set(at.targets.map((t) => parentOf(t.path)));
  return (
    <DropdownMenuSub open={open} onOpenChange={setOpen}>
      <DropdownMenuSubTrigger>
        {ICONS.move}
        <span className="min-w-0 flex-1 truncate">{item.label}</span>
        {item.keys && <DropdownMenuShortcut className="mr-2">{keyText(item.keys)}</DropdownMenuShortcut>}
      </DropdownMenuSubTrigger>
      <DropdownMenuSubContent className="max-h-80 min-w-48 overflow-y-auto">
        {places.map((d) => {
          const here = from.size === 1 && from.has(d.path);
          return (
            <DropdownMenuItem key={d.path} disabled={here} title={here ? MOVE_HERE : d.path} className={row} style={{ paddingLeft: 8 + d.depth * 12 }} onSelect={() => actions.moveTo(at.targets, d.path)}>
              <Folder />
              <span className="min-w-0 flex-1 truncate">{d.name}</span>
              {here && <span className="ml-4 text-2xs text-fg-faint">{MOVE_HERE}</span>}
            </DropdownMenuItem>
          );
        })}
        {places.length > 0 && <DropdownMenuSeparator />}
        <DropdownMenuItem onSelect={() => actions.moveTo(at.targets, null)}>
          <FolderOpen />
          Choose folder…
        </DropdownMenuItem>
      </DropdownMenuSubContent>
    </DropdownMenuSub>
  );
}

/** Asked once before several clips go to the trash. */
export function TrashDialog({ count, onConfirm, onCancel }: { count: number | null; onConfirm: () => void; onCancel: () => void }) {
  return (
    <Dialog open={count !== null} onOpenChange={(o) => !o && onCancel()}>
      <DialogContent hideClose className="max-w-xs">
        <DialogHeader className="pb-4">
          <DialogTitle>{trashQuestion(count ?? 0)}</DialogTitle>
        </DialogHeader>
        <DialogFooter>
          <Button onClick={onCancel}>Cancel</Button>
          <Button variant="danger" autoFocus onClick={onConfirm}>
            Move to trash
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
