import type { Effects, ExportSettings } from "./api.ts";

/** Where an aspect crop sits (x, y: 0..1 from the top-left) and how far it is zoomed in (1..8). */
export type Frame = Effects["frame"];
export interface Size {
  w: number;
  h: number;
}
export interface Point {
  x: number;
  y: number;
}
export interface Rect extends Point, Size {}

export const FRAME_DEFAULT: Frame = { x: 0.5, y: 0.5, zoom: 1 };
export const MAX_ZOOM = 8;
const MIN_SIDE = 16;

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n));
const evenDown = (n: number) => Math.max(2, Math.floor(n / 2 + 1e-6) * 2);

export const isCentred = (f: Frame): boolean => f.x === FRAME_DEFAULT.x && f.y === FRAME_DEFAULT.y && f.zoom === FRAME_DEFAULT.zoom;

/** What a frame change did, for the undo history. */
export function describeFrame(a: Frame, b: Frame): { kind: string; label: string } {
  if (isCentred(b)) return { kind: "reset", label: "reset crop frame" };
  return a.zoom !== b.zoom ? { kind: "zoom", label: "zoom crop frame" } : { kind: "move", label: "move crop frame" };
}

/** The frame with every field in range; a missing or broken one is centred. */
export function clampFrame(f: Partial<Frame> | null | undefined): Frame {
  const n = (v: unknown, d: number) => (typeof v === "number" && Number.isFinite(v) ? v : d);
  return { x: clamp(n(f?.x, 0.5), 0, 1), y: clamp(n(f?.y, 0.5), 0, 1), zoom: clamp(n(f?.zoom, 1), 1, MAX_ZOOM) };
}

/** The same frame at 0.1% and 0.01x, for storing. */
export const roundFrame = (f: Frame): Frame => ({ x: Math.round(f.x * 1000) / 1000, y: Math.round(f.y * 1000) / 1000, zoom: Math.round(f.zoom * 100) / 100 });

/** The frame moved by (dx, dy) of the room, zoom kept. */
export const nudgeFrame = (f: Frame, dx: number, dy: number): Frame => roundFrame(clampFrame({ ...f, x: f.x + dx, y: f.y + dy }));

/** The frame zoomed by `by`, position kept. */
export const zoomFrame = (f: Frame, by: number): Frame => roundFrame(clampFrame({ ...f, zoom: f.zoom + by }));

/** The largest even box of shape `a` inside `pic` (even-sized), then divided by the zoom, never under 16 px a side. Mirrors `reframe` in plan.rs. */
export function zoomedBox(pic: Size, a: Size, zoom: number): Size {
  const fit = (side: number, num: number, den: number) => evenDown((side * num) / den);
  const base = pic.w / pic.h > a.w / a.h ? { w: fit(pic.h, a.w, a.h), h: pic.h } : { w: pic.w, h: fit(pic.w, a.h, a.w) };
  if (zoom <= 1) return base;
  const k = Math.min(1, Math.max(1 / clamp(zoom, 1, MAX_ZOOM), MIN_SIDE / Math.min(base.w, base.h)));
  return { w: fit(base.w, k, 1), h: fit(base.h, k, 1) };
}

/** The crop box inside `pic` and where its top-left corner is. Centred is ffmpeg's own centre; otherwise the corner is on even pixels. */
export function cropBox(pic: Size, a: Size, frame: Frame): Rect {
  const f = clampFrame(frame);
  const size = zoomedBox(pic, a, f.zoom);
  if (isCentred(f)) return { x: (pic.w - size.w) / 2, y: (pic.h - size.h) / 2, ...size };
  const place = (room: number, t: number) => Math.round((room * t) / 2) * 2;
  return { x: place(pic.w - size.w, f.x), y: place(pic.h - size.h, f.y), ...size };
}

/** The picture of a `natural`-sized video shown object-contain in a `box`, in the box's pixels. */
export function pictureRect(box: Size, natural: Size): Rect {
  if (!(natural.w > 0 && natural.h > 0 && box.w > 0 && box.h > 0)) return { x: 0, y: 0, w: 0, h: 0 };
  const k = Math.min(box.w / natural.w, box.h / natural.h);
  const w = natural.w * k;
  const h = natural.h * k;
  return { x: (box.w - w) / 2, y: (box.h - h) / 2, w, h };
}

type Picture = Pick<ExportSettings, "crop" | "rotate" | "flipH" | "flipV">;

/** The picture the aspect step sees, and the way between it and the source: manual crop, then rotation, then flips (the order of the export). */
export function orient(display: Size, s: Picture) {
  const c = s.crop;
  const cw = c ? Math.max(2, (display.w - c.left - c.right) & ~1) : display.w;
  const ch = c ? Math.max(2, (display.h - c.top - c.bottom) & ~1) : display.h;
  const left = c ? Math.min(c.left, display.w - cw) : 0;
  const top = c ? Math.min(c.top, display.h - ch) : 0;
  const turn = ((s.rotate % 360) + 360) % 360;
  const quarter = turn === 90 || turn === 270;
  const pw = quarter ? ch : cw;
  const ph = quarter ? cw : ch;
  const toFinal = (p: Point): Point => {
    const x = p.x - left;
    const y = p.y - top;
    const [rx, ry] = turn === 90 ? [ch - y, x] : turn === 180 ? [cw - x, ch - y] : turn === 270 ? [y, cw - x] : [x, y];
    return { x: s.flipH ? pw - rx : rx, y: s.flipV ? ph - ry : ry };
  };
  const toSource = (p: Point): Point => {
    const fx = s.flipH ? pw - p.x : p.x;
    const fy = s.flipV ? ph - p.y : p.y;
    const [x, y] = turn === 90 ? [fy, ch - fx] : turn === 180 ? [cw - fx, ch - fy] : turn === 270 ? [cw - fy, fx] : [fx, fy];
    return { x: x + left, y: y + top };
  };
  return { crop: { x: left, y: top, w: cw, h: ch } as Rect, final: { w: pw, h: ph } as Size, toFinal, toSource };
}

const rectOf = (a: Point, b: Point): Rect => ({ x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y) });
const mapRect = (r: Rect, to: (p: Point) => Point): Rect => rectOf(to(r), to({ x: r.x + r.w, y: r.y + r.h }));

/** What the player shows for a frame. All rects are in source pixels (the picture as the player shows it). */
export interface FrameGeometry {
  /** What the manual crop keeps. */
  crop: Rect;
  /** What the aspect crop keeps: the box the export cuts. */
  box: Rect;
  /** The box in the picture after crop, rotation and flips, with its size as exported before scaling. */
  boxFinal: Rect;
  /** Picture after crop, rotation and flips, even-sized. */
  final: Size;
  /** The box at zoom 1. */
  base: Size;
  /** The aspect shape. */
  shape: Size;
  toFinal: (p: Point) => Point;
  toSource: (p: Point) => Point;
}

export function frameGeometry(display: Size, s: Picture, a: Size, frame: Frame): FrameGeometry {
  const o = orient(display, s);
  const final = { w: evenDown(o.final.w), h: evenDown(o.final.h) };
  const boxFinal = cropBox(final, a, frame);
  return { crop: o.crop, box: mapRect(boxFinal, o.toSource), boxFinal, final, base: zoomedBox(final, a, 1), shape: a, toFinal: o.toFinal, toSource: o.toSource };
}

/** The frame after dragging the box by `delta` source pixels from where it was at `start`. */
export function moveFrame(g: FrameGeometry, start: Frame, delta: Point): Frame {
  const from = g.toFinal({ x: 0, y: 0 });
  const to = g.toFinal(delta);
  const roomX = g.final.w - g.boxFinal.w;
  const roomY = g.final.h - g.boxFinal.h;
  const x = roomX > 0 ? clamp((g.boxFinal.x + to.x - from.x) / roomX, 0, 1) : start.x;
  const y = roomY > 0 ? clamp((g.boxFinal.y + to.y - from.y) / roomY, 0, 1) : start.y;
  return roundFrame(clampFrame({ ...start, x, y }));
}

/** The frame with each axis snapped to the centre when the box's centre is within `reach` final pixels of the picture's; `g` is the geometry of `f`. An axis with no room is left alone. */
export function snapFrame(g: FrameGeometry, f: Frame, reach: number): { frame: Frame; x: boolean; y: boolean } {
  const near = (pos: number, size: number, whole: number) => whole - size > 0 && Math.abs(pos + size / 2 - whole / 2) <= reach;
  const x = near(g.boxFinal.x, g.boxFinal.w, g.final.w);
  const y = near(g.boxFinal.y, g.boxFinal.h, g.final.h);
  return { frame: { ...f, x: x ? 0.5 : f.x, y: y ? 0.5 : f.y }, x, y };
}

/** The centre lines of the picture after the manual crop, for the snapped axes, as rects (zero width or height) in source pixels. */
export function guideLines(g: FrameGeometry, snap: { x: boolean; y: boolean }): Rect[] {
  const { w, h } = g.final;
  const line = (a: Point, b: Point) => rectOf(g.toSource(a), g.toSource(b));
  return [...(snap.x ? [line({ x: w / 2, y: 0 }, { x: w / 2, y: h })] : []), ...(snap.y ? [line({ x: 0, y: h / 2 }, { x: w, y: h / 2 })] : [])];
}

export type Corner = "tl" | "tr" | "bl" | "br";

/** The frame after dragging a corner (of the box as the player shows it) to `at`, in source pixels. The opposite corner stays; the shape stays. */
export function resizeFrame(g: FrameGeometry, start: Frame, corner: Corner, at: Point): Frame {
  const { box } = g;
  const anchor = g.toFinal({ x: corner[1] === "l" ? box.x + box.w : box.x, y: corner[0] === "t" ? box.y + box.h : box.y });
  const to = g.toFinal(at);
  const b = g.boxFinal;
  const left = anchor.x <= b.x + b.w / 2;
  const top = anchor.y <= b.y + b.h / 2;
  const wide = Math.max(Math.abs(to.x - anchor.x), (Math.abs(to.y - anchor.y) * g.base.w) / g.base.h);
  const zoom = clamp(g.base.w / Math.max(wide, 1), 1, MAX_ZOOM);
  const size = zoomedBox(g.final, g.shape, zoom);
  const ox = left ? anchor.x : anchor.x - size.w;
  const oy = top ? anchor.y : anchor.y - size.h;
  const roomX = g.final.w - size.w;
  const roomY = g.final.h - size.h;
  return roundFrame(clampFrame({ x: roomX > 0 ? ox / roomX : start.x, y: roomY > 0 ? oy / roomY : start.y, zoom }));
}

/** The size the picture is shown at: the coded size, turned by the container's rotation. */
export const displaySize = (v: { width: number; height: number; rotation: number }): Size => (v.rotation === 90 || v.rotation === 270 ? { w: v.height, h: v.width } : { w: v.width, h: v.height });
