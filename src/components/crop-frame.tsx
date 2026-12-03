import { memo, useEffect, useMemo, useRef, useState } from "react";
import type { ExportSettings } from "@/lib/api";
import { parseAspect } from "@/lib/export-prefs";
import { type Corner, FRAME_DEFAULT, type Frame, frameGeometry, moveFrame, type Point, pictureRect, resizeFrame, type Size } from "@/lib/frame";

const CORNERS: { id: Corner; className: string }[] = [
  { id: "tl", className: "top-0 left-0 cursor-nwse-resize after:top-0 after:left-0" },
  { id: "tr", className: "top-0 right-0 cursor-nesw-resize after:top-0 after:right-0" },
  { id: "bl", className: "bottom-0 left-0 cursor-nesw-resize after:bottom-0 after:left-0" },
  { id: "br", className: "right-0 bottom-0 cursor-nwse-resize after:right-0 after:bottom-0" },
];

/** Pointer movement (px) under which a press on the box is a click. */
const CLICK_SLOP = 3;
/** Longest gap (ms) between two clicks on the box that make a double-click. */
const DOUBLE_MS = 400;
/** Narrowest box (px) that still shows its size. */
const LABEL_MIN = 112;

type Drag = { kind: "move" } | { kind: "size"; corner: Corner };

/**
 * What the export keeps, drawn over the picture: the rest is dimmed. Drag the box to move it, a corner
 * to zoom, double-click to centre. A press on the box without movement is `onClick`; the second of
 * two is `onDouble` (after the frame is centred) instead. The frame being dragged stays here; `onFrame`
 * gets it on release.
 */
export const CropFrame = memo(function CropFrame({
  display,
  settings,
  onFrame,
  onClick,
  onDouble,
}: {
  /** The picture as the player shows it, in pixels. */
  display: Size;
  settings: ExportSettings;
  onFrame: (f: Frame) => void;
  onClick: () => void;
  onDouble: () => void;
}) {
  const root = useRef<HTMLDivElement>(null);
  const [area, setArea] = useState<Size>({ w: 0, h: 0 });
  const [live, setLive] = useState<Frame | null>(null);
  const lastClick = useRef(0);
  const drag = useRef<{ what: Drag; from: Point; start: Frame; at: Frame; moved: boolean; origin: Point; scale: number } | null>(null);

  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => e && setArea({ w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const shape = parseAspect(settings.effects.aspect);
  const frame = live ?? settings.effects.frame;
  const pic = useMemo(() => pictureRect(area, display), [area, display]);
  const g = useMemo(() => (shape ? frameGeometry(display, settings, shape, frame) : null), [display, settings, shape, frame]);
  const geo = useRef(g);
  geo.current = g;
  if (!g || pic.w === 0) return <div ref={root} className="pointer-events-none absolute inset-0" />;
  const k = pic.w / display.w;
  const box = g.box;

  const begin = (what: Drag) => (e: React.PointerEvent<HTMLElement>) => {
    if (e.button !== 0 || !geo.current) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    const r = e.currentTarget.closest<HTMLElement>("[data-picture]")?.getBoundingClientRect();
    drag.current = { what, from: { x: e.clientX, y: e.clientY }, start: frame, at: frame, moved: false, origin: { x: r?.left ?? 0, y: r?.top ?? 0 }, scale: k };
  };
  const move = (e: React.PointerEvent) => {
    const d = drag.current;
    const cur = geo.current;
    if (!d || !cur) return;
    const dx = e.clientX - d.from.x;
    const dy = e.clientY - d.from.y;
    if (!d.moved && Math.hypot(dx, dy) < CLICK_SLOP) return;
    d.moved = true;
    d.at = d.what.kind === "move" ? moveFrame(cur, d.start, { x: dx / d.scale, y: dy / d.scale }) : resizeFrame(cur, d.start, d.what.corner, { x: (e.clientX - d.origin.x) / d.scale, y: (e.clientY - d.origin.y) / d.scale });
    setLive(d.at);
  };
  const end = () => {
    const d = drag.current;
    drag.current = null;
    if (!d) return;
    if (d.moved) onFrame(d.at);
    else if (d.what.kind === "move") {
      const now = performance.now();
      if (now - lastClick.current < DOUBLE_MS) {
        lastClick.current = 0;
        onFrame(FRAME_DEFAULT);
        onDouble();
      } else {
        lastClick.current = now;
        onClick();
      }
    }
    setLive(null);
  };

  return (
    <div ref={root} className="pointer-events-none absolute inset-0">
      <div data-picture className="absolute overflow-hidden" style={{ left: pic.x, top: pic.y, width: pic.w, height: pic.h }}>
        <div
          className="pointer-events-auto absolute cursor-move touch-none border border-white shadow-[0_0_0_9999px_var(--overlay)] select-none"
          style={{ left: box.x * k, top: box.y * k, width: box.w * k, height: box.h * k }}
          onPointerDown={begin({ kind: "move" })}
          onPointerMove={move}
          onPointerUp={end}
          onPointerCancel={end}
        >
          {CORNERS.map((c) => (
            <div
              key={c.id}
              className={`absolute size-4 after:absolute after:size-2 after:bg-white after:content-[''] ${c.className}`}
              onPointerDown={begin({ kind: "size", corner: c.id })}
            />
          ))}
          {box.w * k >= LABEL_MIN && <span className="pointer-events-none absolute top-1 left-3 rounded-sm bg-overlay px-1 text-2xs text-white tabular">{`${g.boxFinal.w}×${g.boxFinal.h}`}</span>}
        </div>
      </div>
    </div>
  );
});
