import assert from "node:assert/strict";
import { test } from "node:test";
import * as R from "./reel.ts";

const item = (name: string, start: number, end: number, source = 60): R.NewPiece => ({ input: `/v/${name}.mp4`, name, start, end, source, thumb: null });
const names = (r: R.Reel) => r.list.map((p) => p.name).join(",");
const abc = () => R.add(R.empty(), [item("a", 0, 4), item("b", 10, 15), item("c", 2, 3)]);

test("adding appends, numbers the pieces and selects the last one", () => {
  const r = abc();
  assert.equal(names(r), "a,b,c");
  assert.equal(r.selected, 2);
  assert.deepEqual(new Set(r.list.map((p) => p.id)).size, 3);
  const more = R.add(r, [item("d", 0, 1)]);
  assert.equal(names(more), "a,b,c,d");
  assert.equal(more.selected, 3);
  assert.equal(R.add(r, []), r);
});

test("ids are never reused after a removal", () => {
  const r = R.add(R.remove(abc(), 0), [item("d", 0, 1)]);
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

test("update replaces the range of the selected piece and drops its thumbnail", () => {
  let r = R.setThumb(abc(), 1, "/t.jpg");
  r = R.select(r, 0);
  const u = R.update(r, { start: 1, end: 2 });
  assert.deepEqual([u.list[0].start, u.list[0].end], [1, 2]);
  assert.equal(R.update(u, { start: 1, end: 2 }), u);
  const withThumb = R.setThumb(u, u.list[0].id, "/x.jpg");
  assert.equal(R.update(withThumb, { start: 3, end: 4 }).list[0].thumb, null);
  assert.equal(R.update(r, { start: 0, end: 1 }, 9), r);
  assert.equal(R.update(u, { start: 5, end: 6 }, 1).list[1].start, 5);
});

test("thumbnails are set by id, and only when they change", () => {
  const r = abc();
  const id = r.list[1].id;
  const t = R.setThumb(r, id, "/t.jpg");
  assert.equal(t.list[1].thumb, "/t.jpg");
  assert.equal(R.setThumb(t, id, "/t.jpg"), t);
  assert.equal(R.setThumb(t, 99, "/u.jpg"), t);
});

test("the thumbnail frame is the one at the middle of the piece", () => {
  const p = (start: number, end: number, source = 60) => ({ ...item("x", start, end, source), id: 1 });
  assert.equal(R.thumbIndex(p(0, 60)), 24);
  assert.equal(R.thumbIndex(p(0, 1)), 0);
  assert.equal(R.thumbIndex(p(59, 60)), 47);
  assert.equal(R.thumbIndex(p(0, 1, 0)), 0);
});

test("clear empties the reel", () => {
  const c = R.clear(abc());
  assert.deepEqual([c.list.length, c.selected], [0, 0]);
  assert.equal(R.clear(c), c);
});

test("totals, with and without crossfade", () => {
  const r = abc(); // 4 + 5 + 1
  assert.equal(R.total(r), 10);
  assert.equal(R.total(r, 0.5), 9);
  assert.equal(R.total(R.empty(), 0.5), 0);
  assert.equal(R.total(R.add(R.empty(), [item("a", 0, 4)]), 0.5), 4);
  assert.equal(R.length(r.list[1]), 5);
});

test("a piece shorter than twice the crossfade is named", () => {
  const r = abc();
  const bad = R.tooShort(r, 0.6);
  assert.equal(bad?.index, 2);
  assert.equal(bad?.piece.name, "c");
  assert.equal(R.tooShort(r, 0.5), null);
  assert.equal(R.tooShort(r, 0), null);
  assert.equal(R.tooShort(R.add(R.empty(), [item("a", 0, 0.1)]), 1), null);
});
