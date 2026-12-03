import { Blend, RefreshCw, Trash2, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Kbd } from "@/components/ui/misc";
import { Switch } from "@/components/ui/switch";
import { Tooltip } from "@/components/ui/tooltip";
import { fileUrl } from "@/lib/api";
import { length, type Reel, type ReelPiece } from "@/lib/reel";
import { formatTime } from "@/lib/time";
import { cn } from "@/lib/utils";

export interface Fade {
  on: boolean;
  seconds: number;
}

interface Props {
  reel: Reel;
  missing: string[];
  fade: Fade;
  /** Why the crossfade cannot be used right now. */
  fadeBlocked: string | null;
  onFade: (f: Fade) => void;
  /** Resolution · fps · bitrate · size · length of the export. */
  summary: string;
  /** What stops Export reel, or null. */
  problem: string | null;
  busy: boolean;
  canUpdate: boolean;
  onSelect: (i: number) => void;
  onRemove: (i: number) => void;
  onMove: (from: number, to: number) => void;
  onUpdate: () => void;
  onClear: () => void;
  onExport: () => void;
}

const DRAG_PX = 4;

export function ReelStrip({ reel, missing, fade, fadeBlocked, onFade, summary, problem, busy, canUpdate, onSelect, onRemove, onMove, onUpdate, onClear, onExport }: Props) {
  const row = useRef<HTMLDivElement>(null);
  const selectedRef = useRef<HTMLDivElement>(null);
  // Dragging: `from` is the grabbed piece, `over` the place it would drop at.
  const [drag, setDrag] = useState<{ from: number; over: number } | null>(null);
  const press = useRef<{ from: number; x: number; started: boolean } | null>(null);
  const [text, setText] = useState(String(fade.seconds));
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll when the selection or the piece count changes
  useEffect(() => selectedRef.current?.scrollIntoView({ block: "nearest", inline: "nearest" }), [reel.selected, reel.list.length]);
  useEffect(() => setText(String(fade.seconds)), [fade.seconds]);
  if (reel.list.length === 0) return null;

  const total = reel.list.length;
  const placeAt = (x: number) => {
    const kids = Array.from(row.current?.querySelectorAll<HTMLElement>("[data-piece]") ?? []);
    let over = kids.length - 1;
    for (let i = 0; i < kids.length; i++) {
      const r = kids[i].getBoundingClientRect();
      if (x < r.left + r.width / 2) {
        over = i;
        break;
      }
    }
    return over;
  };
  const onDown = (e: React.PointerEvent, i: number) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest("[data-remove]")) return;
    press.current = { from: i, x: e.clientX, started: false };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  };
  const onMoveEvt = (e: React.PointerEvent) => {
    const p = press.current;
    if (!p) return;
    if (!p.started && Math.abs(e.clientX - p.x) < DRAG_PX) return;
    p.started = true;
    setDrag({ from: p.from, over: placeAt(e.clientX) });
  };
  const onUp = (e: React.PointerEvent) => {
    const p = press.current;
    press.current = null;
    if (!p) return;
    if (p.started) onMove(p.from, placeAt(e.clientX));
    else onSelect(p.from);
    setDrag(null);
  };
  const commitSeconds = (v: string) => {
    const n = Number.parseFloat(v.replace(",", "."));
    if (n > 0 && n <= 10) onFade({ ...fade, seconds: Math.round(n * 100) / 100 });
    else setText(String(fade.seconds));
  };
  const on = fade.on && !fadeBlocked;
  const note = problem ?? (fade.on ? fadeBlocked : null);

  return (
    <div className="flex min-w-0 flex-col gap-1 border-b border-line pb-2" role="group" aria-label="Reel">
      <div className="flex min-w-0 items-center gap-2">
        <span className="shrink-0 text-sm font-medium text-fg" title={summary}>
          Reel
        </span>
        <span className="shrink-0 text-xs text-fg-muted tabular">
          {total}
          <span className="hidden @xl:inline"> {total === 1 ? "piece" : "pieces"}</span>
        </span>
        <div
          ref={row}
          className="flex min-w-0 flex-1 gap-1 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
          onWheel={(e) => {
            if (row.current && e.deltaX === 0) row.current.scrollLeft += e.deltaY;
          }}
          role="list"
          aria-label="Reel pieces"
          onPointerMove={onMoveEvt}
          onPointerUp={onUp}
          onPointerCancel={() => {
            press.current = null;
            setDrag(null);
          }}
        >
          {reel.list.map((p, i) => (
            <Chip
              key={p.id}
              ref={i === reel.selected ? selectedRef : undefined}
              piece={p}
              index={i}
              selected={i === reel.selected}
              missing={missing.includes(p.input)}
              dragging={drag?.from === i}
              mark={drag && drag.from !== i && drag.over === i ? (drag.from < i ? "after" : "before") : null}
              canUpdate={canUpdate && i === reel.selected}
              onDown={onDown}
              onRemove={onRemove}
              onUpdate={onUpdate}
            />
          ))}
        </div>
        <Tooltip label={fadeBlocked ?? <>Crossfade <Kbd>Alt</Kbd> <Kbd>C</Kbd></>}>
          <label className={cn("flex shrink-0 items-center gap-2 text-xs", fadeBlocked ? "text-fg-faint" : "text-fg-muted")}>
            <Switch checked={on} disabled={!!fadeBlocked} onCheckedChange={(v) => onFade({ ...fade, on: v })} aria-label="Crossfade" />
            {!on && <Blend className="size-3.5 @xl:hidden" />}
            <span className="hidden @xl:inline">Crossfade</span>
          </label>
        </Tooltip>
        {on && (
          <div className="flex shrink-0 items-center gap-1">
            <Input
              className="h-6 w-10 px-1 tabular"
              inputMode="decimal"
              aria-label="Crossfade length in seconds"
              value={text}
              onChange={(e) => setText(e.target.value)}
              onBlur={(e) => commitSeconds(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && commitSeconds(e.currentTarget.value)}
            />
            <span className="text-xs text-fg-muted">s</span>
          </div>
        )}
        <Tooltip label={<>Clear <Kbd>Alt</Kbd> <Kbd>Shift</Kbd> <Kbd>Delete</Kbd></>}>
          <Button variant="ghost" size="icon" className="shrink-0" aria-label="Clear the reel" onClick={onClear}>
            <Trash2 />
          </Button>
        </Tooltip>
        <Tooltip label={<>Export reel <Kbd>Ctrl</Kbd> <Kbd>Shift</Kbd> <Kbd>R</Kbd>{summary ? ` · ${summary}` : ""}</>}>
          <Button variant="primary" size="sm" className="shrink-0" disabled={busy || !!problem} onClick={onExport}>
            Export reel
          </Button>
        </Tooltip>
      </div>
      <div className={cn("min-w-0 truncate text-xs tabular", note ? "text-warning" : "hidden text-fg [@media(min-height:640px)]:block")} title={note ?? summary}>
        {note ?? summary}
      </div>
    </div>
  );
}

function Chip({
  ref,
  piece,
  index,
  selected,
  missing,
  dragging,
  mark,
  canUpdate,
  onDown,
  onRemove,
  onUpdate,
}: {
  ref?: React.Ref<HTMLDivElement>;
  piece: ReelPiece;
  index: number;
  selected: boolean;
  missing: boolean;
  dragging: boolean;
  mark: "before" | "after" | null;
  canUpdate: boolean;
  onDown: (e: React.PointerEvent, i: number) => void;
  onRemove: (i: number) => void;
  onUpdate: () => void;
}) {
  return (
    <div
      ref={ref}
      data-piece
      role="listitem"
      aria-current={selected}
      title={`${piece.input}\n${formatTime(piece.start)}–${formatTime(piece.end)}`}
      className={cn(
        "relative flex h-8 shrink-0 touch-none items-center gap-2 rounded-sm border pr-1 select-none",
        selected ? "border-accent bg-accent-subtle" : "border-line hover:bg-hover",
        missing && "border-danger",
        dragging && "opacity-50",
        mark === "before" && "before:absolute before:-left-1 before:inset-y-0 before:w-0.5 before:bg-accent",
        mark === "after" && "after:absolute after:-right-1 after:inset-y-0 after:w-0.5 after:bg-accent",
      )}
      onPointerDown={(e) => onDown(e, index)}
    >
      <div className="h-full w-12 shrink-0 overflow-hidden rounded-l-sm bg-active">
        {piece.thumb && <img src={fileUrl(piece.thumb)} alt="" draggable={false} className="size-full object-cover" />}
      </div>
      <div className="flex min-w-0 flex-col">
        <span className={cn("max-w-16 truncate @xl:max-w-28 text-xs leading-4", missing ? "text-danger" : "text-fg")}>{piece.name}</span>
        <span className="text-2xs leading-3 text-fg-muted tabular">{missing ? "Not found" : formatTime(length(piece))}</span>
      </div>
      {canUpdate && (
        <Tooltip label={<>Update from current segment <Kbd>Alt</Kbd> <Kbd>U</Kbd></>}>
          <Button variant="ghost" size="icon-sm" className="size-5" aria-label="Update piece from current segment" onClick={onUpdate}>
            <RefreshCw />
          </Button>
        </Tooltip>
      )}
      <Tooltip label={<>Remove <Kbd>Alt</Kbd> <Kbd>Delete</Kbd></>}>
        <Button data-remove variant="ghost" size="icon-sm" className="size-5" aria-label={`Remove piece ${index + 1}`} onClick={() => onRemove(index)}>
          <X />
        </Button>
      </Tooltip>
    </div>
  );
}
