import { VolumeX, X } from "lucide-react";
import { useEffect, useRef } from "react";
import { Button } from "@/components/ui/button";
import { Tooltip } from "@/components/ui/tooltip";
import { type Segment, type Segments, speedOf, volumeOf } from "@/lib/segments";
import { formatTime } from "@/lib/time";
import { cn, revealX } from "@/lib/utils";

/** The speed and volume of a segment when they are not the defaults: `0.5×`, a muted icon or `50%`. */
export function SegmentMarks({ seg }: { seg: Segment }) {
  const speed = speedOf(seg);
  const volume = volumeOf(seg);
  if (speed === 1 && volume === 1) return null;
  return (
    <span className="flex items-center gap-1 tabular">
      {speed !== 1 && <span>{speed}×</span>}
      {volume === 0 ? <VolumeX className="size-3" aria-label="Muted" /> : volume !== 1 && <span>{Math.round(volume * 100)}%</span>}
    </span>
  );
}

/** One chip per segment, in time order. Takes no room while there is a single segment. */
export function SegmentStrip({ segments, onActivate, onRemove }: { segments: Segments; onActivate: (i: number) => void; onRemove: (i: number) => void }) {
  const active = useRef<HTMLDivElement>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll when the active one changes
  useEffect(() => revealX(active.current?.parentElement ?? null, active.current), [segments.active]);
  if (segments.list.length < 2) return null;
  return (
    <div className="flex gap-1 overflow-x-auto px-3 pb-2" role="list" aria-label="Segments">
      {segments.list.map((x, i) => {
        const on = i === segments.active;
        return (
          <div
            key={x.start}
            ref={on ? active : undefined}
            role="listitem"
            className={cn("flex h-6 shrink-0 items-center rounded-sm border", on ? "border-accent bg-accent-subtle" : "border-line hover:bg-hover")}
          >
            <button
              type="button"
              className="flex h-full items-center gap-2 pr-1 pl-2 text-xs tabular"
              aria-current={on}
              onClick={() => onActivate(i)}
            >
              <span className={cn("font-medium", on ? "text-accent" : "text-fg")}>{i + 1}</span>
              <span className="text-fg-muted">
                {formatTime(x.start)}–{formatTime(x.end)}
              </span>
              <span className="text-fg">{formatTime(x.end - x.start)}</span>
              <span className="text-accent">
                <SegmentMarks seg={x} />
              </span>
            </button>
            <Tooltip label={<>Remove segment {i + 1}</>}>
              <Button variant="ghost" size="icon-sm" className="size-5" aria-label={`Remove segment ${i + 1}`} onClick={() => onRemove(i)}>
                <X />
              </Button>
            </Tooltip>
          </div>
        );
      })}
    </div>
  );
}
