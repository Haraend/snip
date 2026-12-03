import { useEffect, useRef, useState } from "react";
import { fileUrl } from "@/lib/api";
import { activate, activeOf, hit, resize, type Segments } from "@/lib/segments";
import { formatTime, tickStep } from "@/lib/time";
import { cn } from "@/lib/utils";

type Drag = "seek" | "in" | "out";

const SLOT_W = 84; // ~16:9 at the 48px track height

/**
 * Filmstrip track with in/out handles and a playhead. Dragging on the track scrubs; dragging a
 * handle moves that edge (and shows that frame). Hovering shows the nearest filmstrip frame.
 */
export function Timeline({
  duration,
  time,
  segments,
  frames,
  onSegments,
  onSeek,
  onScrub,
}: {
  duration: number;
  time: number;
  segments: Segments;
  frames: (string | null)[];
  onSegments: (s: Segments) => void;
  /** `final` is false while dragging. */
  onSeek: (t: number, final: boolean) => void;
  onScrub: (active: boolean) => void;
}) {
  const track = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  const [hover, setHover] = useState<number | null>(null);
  const [drag, setDrag] = useState<Drag | null>(null);
  const segRef = useRef(segments);
  segRef.current = segments;
  const sel = activeOf(segments);

  useEffect(() => {
    const el = track.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setWidth(el.clientWidth));
    ro.observe(el);
    setWidth(el.clientWidth);
    return () => ro.disconnect();
  }, []);

  const d = duration > 0 ? duration : 1;
  const pct = (t: number) => `${(Math.min(Math.max(t, 0), d) / d) * 100}%`;
  const timeAt = (clientX: number) => {
    const r = track.current?.getBoundingClientRect();
    if (!r || r.width === 0) return 0;
    return Math.min(Math.max(((clientX - r.left) / r.width) * d, 0), d);
  };

  const apply = (kind: Drag, t: number, final: boolean) => {
    if (kind === "seek") {
      onSeek(t, final);
      return;
    }
    const next = resize(segRef.current, kind, t, d);
    segRef.current = next;
    onSegments(next);
    const a = activeOf(next);
    onSeek(kind === "in" ? a.start : a.end, final);
  };

  const down = (kind: Drag) => (e: React.PointerEvent) => {
    if (e.button !== 0 || duration <= 0) return;
    e.stopPropagation();
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    setDrag(kind);
    onScrub(true);
    const t = timeAt(e.clientX);
    if (kind === "seek") {
      // Clicking another segment makes it the active one.
      const i = hit(segRef.current, t);
      if (i >= 0 && i !== segRef.current.active) onSegments(activate(segRef.current, i));
    }
    apply(kind, t, false);
  };
  const move = (e: React.PointerEvent) => {
    const t = timeAt(e.clientX);
    setHover(t);
    if (drag) apply(drag, t, false);
  };
  const up = (e: React.PointerEvent) => {
    if (!drag) return;
    apply(drag, timeAt(e.clientX), true);
    setDrag(null);
    onScrub(false);
  };

  // Filmstrip: as many slots as fit, each showing the generated frame nearest its centre.
  const slots = Math.max(1, Math.ceil(width / SLOT_W));
  const frameFor = (t: number) => (frames.length ? frames[Math.min(frames.length - 1, Math.floor((t / d) * frames.length))] : null);
  const step = tickStep(d, width);
  const ticks: number[] = [];
  // Labels near the right edge would be clipped; skip them.
  for (let t = 0; t <= d + 1e-6 && ticks.length < 200; t += step) if (t === 0 || (t / d) * width < width - 28) ticks.push(t);
  // Stretches of the video no segment covers.
  const gaps: { start: number; end: number }[] = [];
  let at = 0;
  for (const x of segments.list) {
    if (x.start > at) gaps.push({ start: at, end: x.start });
    at = Math.max(at, x.end);
  }
  if (at < d) gaps.push({ start: at, end: d });
  const hoverFrame = hover != null ? frameFor(hover) : null;
  const hoverLeft = hover != null ? Math.min(Math.max((hover / d) * width, 80), Math.max(80, width - 80)) : 0;

  return (
    <div className="relative px-3 pt-1 pb-2 select-none">
      {/* Ruler */}
      <div className="relative h-4">
        {ticks.map((t) => (
          <span
            key={t}
            className="absolute top-0 -translate-x-1/2 text-2xs text-fg-faint tabular first:translate-x-0"
            style={{ left: pct(t) }}
          >
            {formatTime(t, step < 1 ? 1 : 0)}
          </span>
        ))}
      </div>
      <div
        ref={track}
        className={cn("relative h-12 touch-none", duration > 0 ? "cursor-pointer" : "pointer-events-none opacity-50")}
        onPointerDown={down("seek")}
        onPointerMove={move}
        onPointerUp={up}
        onPointerCancel={up}
        onPointerLeave={() => !drag && setHover(null)}
      >
        <div className="absolute inset-0 flex overflow-hidden rounded-md bg-raised">
          {Array.from({ length: slots }, (_, i) => {
            const f = frameFor(((i + 0.5) / slots) * d);
            return (
              <div key={i} className="h-full min-w-0 flex-1 border-r border-panel last:border-r-0">
                {f && <img src={fileUrl(f)} alt="" draggable={false} className="size-full object-cover" />}
              </div>
            );
          })}
          {/* Outside the selection is dimmed. */}
          <div className="absolute inset-y-0 left-0 bg-overlay" style={{ width: pct(sel.start) }} />
          <div className="absolute inset-y-0 right-0 bg-overlay" style={{ left: pct(sel.end) }} />
        </div>
        {/* Segment frames: the active one full, the others dimmer. */}
        {duration > 0 && segments.list.map((x, i) =>
          i === segments.active ? null : (
            <div
              key={x.start}
              className="pointer-events-none absolute inset-y-0 rounded-md border-2 border-accent/50 bg-accent-subtle"
              style={{ left: pct(x.start), width: `calc(${pct(x.end)} - ${pct(x.start)})` }}
            />
          ),
        )}
        {duration > 0 && (
          <>
            <div
              className="pointer-events-none absolute inset-y-0 rounded-md border-2 border-accent"
              style={{ left: pct(sel.start), width: `calc(${pct(sel.end)} - ${pct(sel.start)})` }}
            />
            <Handle side="in" left={pct(sel.start)} active={drag === "in"} onPointerDown={down("in")} />
            <Handle side="out" left={pct(sel.end)} active={drag === "out"} onPointerDown={down("out")} />
          </>
        )}
        {/* Hover line */}
        {hover != null && !drag && <div className="pointer-events-none absolute inset-y-0 w-px bg-fg-faint" style={{ left: pct(hover) }} />}
        {/* Playhead */}
        <div className="pointer-events-none absolute -top-1 -bottom-1 w-0.5 -translate-x-1/2 rounded-full bg-fg" style={{ left: pct(time) }} />
        {hover != null && (
          <div
            className="pointer-events-none absolute bottom-full z-20 mb-6 flex -translate-x-1/2 flex-col items-center gap-1 rounded-md border border-line-strong bg-raised p-1 shadow-pop"
            style={{ left: hoverLeft }}
          >
            {hoverFrame && <img src={fileUrl(hoverFrame)} alt="" className="h-20 w-36 rounded-sm object-cover" />}
            <span className="px-1 text-xs text-fg tabular">{formatTime(hover)}</span>
          </div>
        )}
      </div>
    </div>
  );
}

function Handle({ side, left, active, onPointerDown }: { side: "in" | "out"; left: string; active: boolean; onPointerDown: (e: React.PointerEvent) => void }) {
  return (
    <div
      role="slider"
      aria-label={side === "in" ? "In point" : "Out point"}
      aria-valuetext={left}
      onPointerDown={onPointerDown}
      className={cn(
        "absolute inset-y-0 z-10 flex w-3 cursor-ew-resize items-center justify-center bg-accent transition-colors hover:bg-accent-hover",
        side === "in" ? "rounded-l-md" : "-translate-x-full rounded-r-md",
        active && "bg-accent-hover",
      )}
      style={{ left }}
    >
      <span className="h-4 w-0.5 rounded-full bg-accent-fg" />
    </div>
  );
}
