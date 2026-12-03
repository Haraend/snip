import assert from "node:assert/strict";
import { test } from "node:test";
import * as H from "./history.ts";

const e = (over: Partial<H.Edit> & { before: unknown; after: unknown }): H.Edit => ({ scope: "a.mp4", slice: "segs", kind: "add", target: null, label: "add segment", merge: false, at: 0, ...over });

test("record, undo and redo walk one step each", () => {
  let h = H.record(H.empty(), e({ before: 1, after: 2 }));
  h = H.record(h, e({ before: 2, after: 3, at: 10 }));
  const u = H.undo(h, "a.mp4");
  assert.equal(u?.step.before, 2);
  const u2 = H.undo(u!.history, "a.mp4");
  assert.equal(u2?.step.before, 1);
  assert.equal(H.undo(u2!.history, "a.mp4"), null);
  const r = H.redo(u2!.history, "a.mp4");
  assert.equal(r?.step.after, 2);
  assert.equal(H.redo(r!.history, "a.mp4")?.step.after, 3);
});

test("a change that leaves the value identical records nothing", () => {
  const h = H.empty();
  assert.equal(H.record(h, e({ before: { x: 1 }, after: { x: 1 } })), h);
});

test("quick repeats of one kind on one target merge; others do not", () => {
  const nudge = (at: number, before: number, after: number, over: Partial<H.Edit> = {}) => e({ kind: "move", target: 0, merge: true, at, before, after, ...over });
  let h = H.record(H.empty(), nudge(0, 0, 1));
  h = H.record(h, nudge(500, 1, 2));
  assert.equal(h.undo.length, 1);
  assert.deepEqual([h.undo[0].before, h.undo[0].after], [0, 2]);
  // The window runs from the last nudge.
  h = H.record(h, nudge(1000, 2, 3));
  assert.equal(h.undo.length, 1);
  h = H.record(h, nudge(1700, 3, 4));
  assert.equal(h.undo.length, 2);
  h = H.record(h, nudge(1800, 4, 5, { target: 1 }));
  assert.equal(h.undo.length, 3);
  h = H.record(h, nudge(1900, 5, 6, { kind: "trim" }));
  assert.equal(h.undo.length, 4);
  h = H.record(h, nudge(2000, 6, 7, { merge: false }));
  assert.equal(h.undo.length, 5);
});

test("nudges that come back to where they started leave no step", () => {
  const n = (at: number, before: number, after: number) => e({ kind: "move", target: 0, merge: true, at, before, after });
  let h = H.record(H.empty(), n(0, 0, 1));
  h = H.record(h, n(100, 1, 0));
  assert.equal(h.undo.length, 0);
});

test("an edit in between stops a merge", () => {
  const n = (at: number, before: number, after: number) => e({ kind: "move", target: 0, merge: true, at, before, after });
  let h = H.record(H.empty(), n(0, 0, 1));
  h = H.record(h, e({ scope: null, slice: "reel", kind: "reel", at: 50, before: "x", after: "y" }));
  h = H.record(h, n(100, 1, 2));
  assert.equal(h.undo.length, 3);
});

test("undo applies the newest step that is global or of the open video", () => {
  let h = H.record(H.empty(), e({ scope: "a.mp4", before: "a0", after: "a1" }));
  h = H.record(h, e({ scope: "b.mp4", before: "b0", after: "b1" }));
  h = H.record(h, e({ scope: null, slice: "reel", before: "r0", after: "r1" }));
  h = H.record(h, e({ scope: "b.mp4", before: "b1", after: "b2" }));
  // On a: the reel step, then a's own; b's stay.
  const u1 = H.undo(h, "a.mp4")!;
  assert.equal(u1.step.before, "r0");
  const u2 = H.undo(u1.history, "a.mp4")!;
  assert.equal(u2.step.before, "a0");
  assert.equal(H.undo(u2.history, "a.mp4"), null);
  assert.equal(u2.history.undo.length, 2);
  // On b they are reachable again, newest first.
  assert.equal(H.undo(u2.history, "b.mp4")?.step.before, "b1");
  // Nothing open: only global steps.
  assert.equal(H.undo(h, null)?.step.before, "r0");
  assert.equal(H.canUndo(u1.history, null), false);
  assert.equal(H.canUndo(u1.history, "b.mp4"), true);
});

test("redo mirrors undo and puts the step back in order", () => {
  let h = H.record(H.empty(), e({ scope: "a.mp4", before: 0, after: 1 }));
  h = H.record(h, e({ scope: "b.mp4", before: 0, after: 1 }));
  h = H.record(h, e({ scope: "a.mp4", before: 1, after: 2 }));
  let u = H.undo(h, "a.mp4")!;
  u = H.undo(u.history, "a.mp4")!;
  assert.equal(H.canRedo(u.history, "b.mp4"), false);
  const r = H.redo(u.history, "a.mp4")!;
  assert.equal(r.step.after, 1);
  assert.deepEqual(r.history.undo.map((s) => s.seq), [1, 2]);
  const r2 = H.redo(r.history, "a.mp4")!;
  assert.deepEqual(r2.history.undo.map((s) => s.seq), [1, 2, 3]);
  assert.equal(H.redo(r2.history, "a.mp4"), null);
});

test("a new edit drops the redo steps of its own scope only", () => {
  let h = H.record(H.empty(), e({ scope: "a.mp4", before: 0, after: 1 }));
  h = H.record(h, e({ scope: "b.mp4", before: 0, after: 1 }));
  h = H.record(h, e({ scope: null, slice: "reel", before: "r0", after: "r1" }));
  h = H.undo(h, "a.mp4")!.history; // reel
  h = H.undo(h, "a.mp4")!.history; // a
  h = H.undo(h, "b.mp4")!.history; // b
  assert.equal(h.redo.length, 3);
  h = H.record(h, e({ scope: "a.mp4", before: 0, after: 5 }));
  assert.deepEqual(h.redo.map((s) => s.scope).sort(), ["b.mp4", null].sort());
  h = H.record(h, e({ scope: null, slice: "frame", before: 1, after: 2 }));
  assert.deepEqual(h.redo.map((s) => s.scope), ["b.mp4"]);
});

test("the list keeps the newest 100 steps", () => {
  let h = H.empty();
  for (let i = 0; i < 130; i++) h = H.record(h, e({ before: i, after: i + 1, at: i * 1000 }));
  assert.equal(h.undo.length, H.MAX_STEPS);
  assert.equal(h.undo[0].before, 30);
  assert.equal(h.undo[99].after, 130);
});
