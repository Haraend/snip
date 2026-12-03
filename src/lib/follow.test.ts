import assert from "node:assert/strict";
import { test } from "node:test";
import type { ClipEntry } from "./api.ts";
import { follow, followEntry, followHistory, followReel, followSegments, followSelection } from "./follow.ts";
import * as H from "./history.ts";
import * as R from "./reel.ts";
import { NONE, toggle } from "./selection.ts";
import type { Segments } from "./segments.ts";

const moves = new Map([["/v/a.mp4", "/v/sub/a2.mp4"]]);
const segs = (...list: [number, number][]): Segments => ({ list: list.map(([start, end]) => ({ start, end })), active: 0 });
const video = (n: string): R.NewVideo => ({ input: `/v/${n}.mp4`, name: `${n}.mp4`, source: 60, thumb: null });

test("a path follows the move, other paths stay", () => {
  assert.equal(follow(moves, "/v/a.mp4"), "/v/sub/a2.mp4");
  assert.equal(follow(moves, "/v/b.mp4"), "/v/b.mp4");
});

test("remembered segments move to the new path", () => {
  const mem = { "/v/a.mp4": segs([0, 4], [10, 12]), "/v/b.mp4": segs([1, 2]) };
  const out = followSegments(mem, moves);
  assert.deepEqual(Object.keys(out).sort(), ["/v/b.mp4", "/v/sub/a2.mp4"]);
  assert.equal(out["/v/sub/a2.mp4"], mem["/v/a.mp4"]);
  assert.equal(followSegments(out, moves), out);
});

test("reel videos keep their place and take the new path and name", () => {
  let r = R.add(R.add(R.empty(), video("a")), video("b"));
  r = R.select(r, 0);
  const out = followReel(r, moves);
  assert.deepEqual(out.list.map((v) => [v.input, v.name, v.id]), [["/v/sub/a2.mp4", "a2.mp4", 1], ["/v/b.mp4", "b.mp4", 2]]);
  assert.equal(out.selected, 0);
  assert.equal(followReel(out, moves), out);
});

test("selection keeps sizes and the anchor", () => {
  let s = toggle(NONE, { path: "/v/b.mp4", size: 5 });
  s = toggle(s, { path: "/v/a.mp4", size: 7 });
  const out = followSelection(s, moves);
  assert.deepEqual([...out.items], [["/v/b.mp4", 5], ["/v/sub/a2.mp4", 7]]);
  assert.equal(out.anchor, "/v/sub/a2.mp4");
  assert.equal(followSelection(NONE, moves), NONE);
});

test("history steps of the video and reels saved in steps follow", () => {
  const reel = R.add(R.empty(), video("a"));
  let h = H.empty();
  const edit = (scope: string | null, slice: string, before: unknown, after: unknown): H.Edit => ({ scope, slice, kind: slice, target: null, label: slice, merge: false, before, after, at: 0 });
  h = H.record(h, edit("/v/a.mp4", "segs", segs([0, 1]), segs([0, 2])));
  h = H.record(h, edit("/v/b.mp4", "segs", segs([0, 1]), segs([0, 3])));
  h = H.undo(h, "/v/a.mp4")!.history;
  h = H.record(h, edit(null, "reel", R.empty(), reel));
  const out = followHistory(h, moves);
  assert.deepEqual(out.undo.map((s) => s.scope), ["/v/b.mp4", null]);
  assert.equal(out.redo[0].scope, "/v/sub/a2.mp4");
  assert.equal((out.undo[1].after as R.Reel).list[0].input, "/v/sub/a2.mp4");
  assert.equal(H.canRedo(out, "/v/sub/a2.mp4"), true);
  assert.equal(H.canRedo(out, "/v/a.mp4"), false);
  assert.equal(followHistory(out, moves), out);
});

test("a list entry takes the new path and name", () => {
  const e = { path: "/v/a.mp4", name: "a.mp4" } as ClipEntry;
  assert.deepEqual([followEntry(e, moves).path, followEntry(e, moves).name], ["/v/sub/a2.mp4", "a2.mp4"]);
  const other = { path: "/v/c.mp4", name: "c.mp4" } as ClipEntry;
  assert.equal(followEntry(other, moves), other);
});
