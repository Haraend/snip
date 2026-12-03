import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { ExportSettings } from "@/lib/api";
import { parseAspect } from "@/lib/export-prefs";
import { type Corner, FRAME_DEFAULT, type Frame, type FrameGeometry, frameGeometry, guideLines, moveFrame, type Point, pictureRect, type Rect, resizeFrame, type Size, snapFrame } from "@/lib/frame";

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

interface Dragging {
  what: Drag;
  from: Point;
  to: Point;
  start: Frame;
  /** The geometry when the drag began: movement is measured from there, not from the box as it moves. */
  geo: FrameGeometry;
  moved: boolean;
  /** Ctrl or Cmd held: no snapping. */
  ctrl: boolean;
  origin: Point;
  scale: number;
}

/** Screen pixels within which a moved box snaps to the picture's centre. */
const SNAP_PX = 8;

/** One of the four solid rectangles around the box. */
const DIM = "pointer-events-none absolute top-0 left-0 bg-overlay";

/**
 * What the export keeps, drawn over the picture: the rest is dimmed. Drag the box to move it, a corner
 * to zoom, double-click to centre. A press on the box without movement is `onClick`; the second of
 * two is `onDouble` (after the frame is centred) instead.
 *
 * The box and the four dimmed rectangles are placed by writing their position and size straight to the
 * elements: a drag draws once per display frame without rendering, and `onFrame` gets the result on release.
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
  const boxEl = useRef<HTMLDivElement>(null);
  const label = useRef<HTMLSpanElement>(null);
  const dims = useRef<(HTMLDivElement | null)[]>([]);
  const guides = useRef<(HTMLDivElement | null)[]>([]);
  const kick = useRef(() => {});
  const [area, setArea] = useState<Size>({ w: 0, h: 0 });
  const [, redraw] = useState(0);
  const lastClick = useRef(0);
  const raf = useRef(0);
  const drag = useRef<Dragging | null>(null);

  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const keys = (e: KeyboardEvent) => {
      const d = drag.current;
      // The modifier's own key event: WebKitGTK reports the state from before it.
      const own = e.key === "Control" || e.key === "Meta";
      const ctrl = own ? e.type === "keydown" : e.ctrlKey || e.metaKey;
      if (!d?.moved || d.ctrl === ctrl) return;
      d.ctrl = ctrl;
      kick.current();
    };
    window.addEventListener("keydown", keys);
    window.addEventListener("keyup", keys);
    const ro = new ResizeObserver(([e]) => e && setArea({ w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(el);
    return () => {
      window.removeEventListener("keydown", keys);
      window.removeEventListener("keyup", keys);
      ro.disconnect();
      cancelAnimationFrame(raf.current);
    };
  }, []);

  const shape = parseAspect(settings.effects.aspect);
  const pic = useMemo(() => pictureRect(area, display), [area, display]);
  const g = useMemo(() => (shape ? frameGeometry(display, settings, shape, settings.effects.frame) : null), [display, settings, shape]);
  const k = pic.w / display.w;

  const paint = (geo: FrameGeometry, lines: Rect[] = []) => {
    const b = boxEl.current;
    if (!b) return;
    const x = Math.round(geo.box.x * k);
    const y = Math.round(geo.box.y * k);
    const w = Math.round(geo.box.w * k);
    const h = Math.round(geo.box.h * k);
    const pw = Math.ceil(pic.w);
    const ph = Math.ceil(pic.h);
    b.style.transform = `translate3d(${x}px,${y}px,0)`;
    b.style.width = `${w}px`;
    b.style.height = `${h}px`;
    // Above, below, left and right of the box.
    const rects = [
      [0, 0, pw, y],
      [0, y + h, pw, ph - y - h],
      [0, y, x, h],
      [x + w, y, pw - x - w, h],
    ];
    rects.forEach(([rx, ry, rw, rh], i) => {
      const el = dims.current[i];
      if (!el) return;
      el.style.transform = `translate3d(${rx}px,${ry}px,0)`;
      el.style.width = `${Math.max(rw, 0)}px`;
      el.style.height = `${Math.max(rh, 0)}px`;
    });
    guides.current.forEach((el, i) => {
      const r = lines[i];
      if (!el) return;
      el.style.display = r ? "block" : "none";
      if (!r) return;
      el.style.transform = `translate3d(${Math.round(r.x * k)}px,${Math.round(r.y * k)}px,0)`;
      el.style.width = `${Math.max(Math.round(r.w * k), 1)}px`;
      el.style.height = `${Math.max(Math.round(r.h * k), 1)}px`;
    });
    if (label.current) {
      label.current.textContent = `${geo.boxFinal.w}×${geo.boxFinal.h}`;
      label.current.style.display = w >= LABEL_MIN ? "" : "none";
    }
  };
  // Every render that is not in the middle of a drag draws the saved frame.
  useLayoutEffect(() => {
    if (g && !drag.current?.moved) paint(g);
  });

  if (!g || !shape || pic.w === 0) return <div ref={root} className="pointer-events-none absolute inset-0" />;

  /** The frame the drag is at, and the guide lines (source pixels) of the axes it snapped on. */
  const resolve = (d: Dragging): { frame: Frame; lines: Rect[] } => {
    if (d.what.kind !== "move") return { frame: resizeFrame(d.geo, d.start, d.what.corner, { x: (d.to.x - d.origin.x) / d.scale, y: (d.to.y - d.origin.y) / d.scale }), lines: [] };
    const frame = moveFrame(d.geo, d.start, { x: (d.to.x - d.from.x) / d.scale, y: (d.to.y - d.from.y) / d.scale });
    if (d.ctrl) return { frame, lines: [] };
    const geo = frameGeometry(display, settings, shape, frame);
    const snap = snapFrame(geo, frame, SNAP_PX / d.scale);
    return { frame: snap.frame, lines: guideLines(geo, snap) };
  };
  kick.current = () => {
    if (raf.current) return;
    raf.current = requestAnimationFrame(() => {
      raf.current = 0;
      const now = drag.current;
      if (!now) return;
      const r = resolve(now);
      paint(frameGeometry(display, settings, shape, r.frame), r.lines);
    });
  };

  const begin = (what: Drag) => (e: React.PointerEvent<HTMLElement>) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    const r = e.currentTarget.closest<HTMLElement>("[data-picture]")?.getBoundingClientRect();
    const at = { x: e.clientX, y: e.clientY };
    drag.current = { what, from: at, to: at, start: settings.effects.frame, geo: g, moved: false, ctrl: e.ctrlKey || e.metaKey, origin: { x: r?.left ?? 0, y: r?.top ?? 0 }, scale: k };
  };
  const move = (e: React.PointerEvent) => {
    const d = drag.current;
    if (!d) return;
    d.to = { x: e.clientX, y: e.clientY };
    if (!d.moved && Math.hypot(d.to.x - d.from.x, d.to.y - d.from.y) < CLICK_SLOP) return;
    d.moved = true;
    d.ctrl = e.ctrlKey || e.metaKey;
    kick.current();
  };
  const end = (e: React.PointerEvent) => {
    const d = drag.current;
    if (d) d.ctrl = e.ctrlKey || e.metaKey;
    drag.current = null;
    cancelAnimationFrame(raf.current);
    raf.current = 0;
    if (!d) return;
    if (d.moved) onFrame(resolve(d).frame);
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
    // Draw the saved frame again, also when the drag ended where it began.
    redraw((n) => n + 1);
  };

  return (
    <div ref={root} className="pointer-events-none absolute inset-0">
      <div data-picture className="absolute overflow-hidden" style={{ left: pic.x, top: pic.y, width: pic.w, height: pic.h }}>
        {[0, 1, 2, 3].map((i) => (
          <div
            key={i}
            ref={(el) => {
              dims.current[i] = el;
            }}
            className={DIM}
          />
        ))}
        {[0, 1].map((i) => (
          <div
            key={i}
            ref={(el) => {
              guides.current[i] = el;
            }}
            className="pointer-events-none absolute top-0 left-0 hidden bg-white/60"
          />
        ))}
        <div
          ref={boxEl}
          className="pointer-events-auto absolute top-0 left-0 cursor-move touch-none border border-white select-none will-change-transform"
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
          <span ref={label} className="pointer-events-none absolute top-1 left-3 rounded-sm bg-overlay px-1 text-2xs text-white tabular" />
        </div>
      </div>
    </div>
  );
});
