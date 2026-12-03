import assert from "node:assert/strict";
import { test } from "node:test";
import * as R from "./reel.ts";
import type { Transition, TransitionStyle } from "./api.ts";
import type { Segments } from "./segments.ts";

const video = (name: string, source = 60): R.NewVideo => ({ input: `/v/${name}.mp4`, name, source, thumb: null });
const names = (r: R.Reel) => r.list.map((p) => p.name).join(",");
const abc = () => ["a", "b", "c"].reduce((r, n) => R.add(r, video(n)), R.empty());
const segs = (...list: [number, number][]): Segments => ({ list: list.map(([start, end]) => ({ start, end })), active: 0 });
const memory: Record<string, Segments> = {
  "/v/a.mp4": segs([0, 4], [10, 12]),
  "/v/b.mp4": segs([10, 15]),
};

test("adding appends a video and selects it; a video already there is only selected", () => {
  const r = abc();
  assert.equal(names(r), "a,b,c");
  assert.equal(r.selected, 2);
  assert.equal(new Set(r.list.map((p) => p.id)).size, 3);
  const again = R.add(r, video("a"));
  assert.equal(names(again), "a,b,c");
  assert.equal(again.selected, 0);
  assert.equal(R.add(R.select(r, 2), video("c")), R.select(r, 2));
});

test("toggle adds, then removes", () => {
  const r = R.toggle(R.empty(), video("a"));
  assert.equal(names(r), "a");
  assert.equal(names(R.toggle(r, video("a"))), "");
  assert.equal(R.indexOf(abc(), "/v/b.mp4"), 1);
  assert.equal(R.indexOf(abc(), "/v/z.mp4"), -1);
});

test("ids are never reused after a removal", () => {
  const r = R.add(R.remove(abc(), 0), video("d"));
  assert.equal(new Set(r.list.map((p) => p.id)).size, 3);
});

test("select and step stay inside the list", () => {
  let r = abc();
  assert.equal(R.select(r, 5), r);
  assert.equal(R.select(r, -1), r);
  r = R.select(r, 0);
  assert.equal(R.step(r, -1), r);
  assert.equal(R.step(r, 1).selected, 1);
  assert.equal(R.step(R.select(r, 2), 1).selected, 2);
});

test("removing keeps the selection in place, on the neighbour at the end", () => {
  let r = R.select(abc(), 1);
  assert.equal(names(R.remove(r, 0)), "b,c");
  assert.equal(R.remove(r, 0).selected, 0);
  const sel = R.remove(r);
  assert.equal(names(sel), "a,c");
  assert.equal(sel.selected, 1);
  assert.equal(R.remove(R.select(r, 2)).selected, 1);
  assert.equal(R.remove(r, 2).selected, 1);
  assert.equal(R.remove(r, 9), r);
  const none = R.remove(R.remove(R.remove(r)));
  assert.deepEqual([none.list.length, none.selected], [0, 0]);
});

test("moving keeps the selection on the same piece", () => {
  const r = R.select(abc(), 0);
  const m = R.move(r, 0, 2);
  assert.equal(names(m), "b,c,a");
  assert.equal(m.list[m.selected].name, "a");
  const other = R.move(R.select(abc(), 1), 0, 2);
  assert.equal(other.list[other.selected].name, "b");
  assert.equal(R.move(r, 1, 1), r);
  assert.equal(R.move(r, 0, 3), r);
});

test("shift moves the selected piece by one and stops at the ends", () => {
  let r = R.select(abc(), 1);
  r = R.shift(r, -1);
  assert.equal(names(r), "b,a,c");
  assert.equal(r.selected, 0);
  assert.equal(R.shift(r, -1), r);
  r = R.shift(R.shift(r, 1), 1);
  assert.equal(names(r), "a,c,b");
  assert.equal(R.shift(r, 1), r);
});

test("thumbnails are set by id, and only when they change", () => {
  const r = abc();
  const id = r.list[1].id;
  const t = R.setThumb(r, id, "/t.jpg");
  assert.equal(t.list[1].thumb, "/t.jpg");
  assert.equal(R.setThumb(t, id, "/t.jpg"), t);
  assert.equal(R.setThumb(t, 99, "/u.jpg"), t);
  assert.equal(R.thumbIndex(), 24);
});

test("clear empties the reel", () => {
  const c = R.clear(abc());
  assert.deepEqual([c.list.length, c.selected], [0, 0]);
  assert.equal(R.clear(c), c);
});

test("flatten gives every video's segments in reel order, and follows the segments", () => {
  const r = R.move(abc(), 2, 0); // c, a, b
  const p = R.flatten(r, (i) => memory[i]);
  assert.deepEqual(
    p.map((x) => [x.name, x.start, x.end, x.video, x.segment, x.count]),
    [
      ["c", 0, 60, 0, 0, 1],
      ["a", 0, 4, 1, 0, 2],
      ["a", 10, 12, 1, 1, 2],
      ["b", 10, 15, 2, 0, 1],
    ],
  );
  // Trimming a video later changes the export; a video never trimmed exports whole.
  const trimmed = R.flatten(r, (i) => (i === "/v/c.mp4" ? segs([5, 9]) : memory[i]));
  assert.deepEqual([trimmed[0].start, trimmed[0].end], [5, 9]);
  assert.deepEqual(R.flatten(R.empty(), () => undefined), []);
});

const XF = (style: TransitionStyle, scope: "videos" | "all", seconds = 0.5): Transition => ({ style, scope, seconds });

test("totals: overlaps by style and scope, speed in the lengths", () => {
  const p = R.flatten(R.add(R.add(R.empty(), video("a")), video("b")), (i) => memory[i]); // a: 4 + 2, b: 5
  assert.equal(R.total(p), 11);
  assert.equal(R.total(p, XF("crossfade", "all")), 11 - 2 * 0.5);
  assert.equal(R.total(p, XF("crossfade", "videos")), 11 - 0.5, "only the a to b join is a video change");
  assert.equal(R.total(p, XF("zoom", "videos", 1)), 10);
  assert.equal(R.total(p, XF("cut", "all")), 11);
  assert.equal(R.total(p, XF("glitch", "all")), 11, "glitch does not overlap");
  assert.equal(R.total([], XF("crossfade", "all")), 0);
  assert.equal(R.total(p.slice(0, 1), XF("crossfade", "all")), 4);
  assert.equal(R.length(p[1]), 2);
  const fast = p.map((x, i) => (i === 0 ? { ...x, speed: 2 } : x));
  assert.equal(R.length(fast[0]), 2);
  assert.equal(R.total(fast), 9);
});

test("flatten carries speed and volume, and toPieces sends them only when set", () => {
  const sp: Segments = { list: [{ start: 0, end: 4, speed: 0.5 }, { start: 6, end: 8, volume: 0 }, { start: 9, end: 10 }], active: 0 };
  const p = R.flatten(R.add(R.empty(), video("a")), () => sp);
  assert.deepEqual(R.toPieces(p).map((x) => [x.speed, x.volume]), [[0.5, undefined], [undefined, 0], [undefined, undefined]]);
  assert.deepEqual(JSON.parse(JSON.stringify(R.toPieces(p)[2])), { input: "/v/a.mp4", start: 9, end: 10 });
  assert.equal(R.length(p[0]), 8);
});

test("a backend 'Piece N' message names the video and segment", () => {
  const p = R.flatten(R.add(R.add(R.empty(), video("a")), video("b")), (i) => memory[i]);
  assert.equal(R.explainPiece("Piece 2 is shorter than 2 × 1 s", p), "a segment 2 is shorter than 2 × 1 s");
  assert.equal(R.explainPiece("Piece 3 is shorter than 2 × 1 s", p), "b is shorter than 2 × 1 s");
  assert.equal(R.explainPiece("Piece 2 is shorter than 2 × 1 s", p, true), "Segment 2 is shorter than 2 × 1 s");
  assert.equal(R.explainPiece("Piece 9 is bad", p), "Piece 9 is bad");
  assert.equal(R.explainPiece("Transitions need re-encoding", p), "Transitions need re-encoding");
});

test("adding several skips the videos already there and leaves the selection", () => {
  const r = R.select(abc(), 0);
  const out = R.addMissing(r, [video("b"), video("d"), video("e"), video("d")]);
  assert.equal(names(out), "a,b,c,d,e");
  assert.equal(out.selected, 0);
  assert.equal(new Set(out.list.map((p) => p.id)).size, 5);
  assert.equal(R.addMissing(r, [video("a"), video("c")]), r);
  assert.equal(names(R.addMissing(R.empty(), [video("x")])), "x");
});
