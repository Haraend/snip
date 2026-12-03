import assert from "node:assert/strict";
import { test } from "node:test";
import type { PlanPreview } from "./api.ts";
import { anchorAt, batchSummary, NONE, paths, range, selectAll, toggle, totalSize, without } from "./selection.ts";

const clips = ["a", "b", "c", "d", "e"].map((p, i) => ({ path: `/v/${p}.mp4`, size: (i + 1) * 100 }));
const ok = (bytes: number | null): PlanPreview => ({ summary: { estimatedBytes: bytes } as PlanPreview["summary"], ext: "mp4", command: null, error: null });

test("ctrl+click toggles one clip and totals the sizes", () => {
  let s = toggle(NONE, clips[0]);
  s = toggle(s, clips[2]);
  assert.deepEqual(paths(s), ["/v/a.mp4", "/v/c.mp4"]);
  assert.equal(totalSize(s), 400);
  s = toggle(s, clips[0]);
  assert.deepEqual(paths(s), ["/v/c.mp4"]);
  assert.equal(s.anchor, "/v/a.mp4");
});

test("shift+click selects the rows between the anchor and the click, either way round", () => {
  let s = anchorAt(NONE, "/v/b.mp4");
  assert.equal(s.items.size, 0);
  s = range(s, clips, "/v/d.mp4");
  assert.deepEqual(paths(s), ["/v/b.mp4", "/v/c.mp4", "/v/d.mp4"]);
  assert.equal(s.anchor, "/v/b.mp4");
  s = range(s, clips, "/v/a.mp4");
  assert.deepEqual(paths(s).sort(), ["/v/a.mp4", "/v/b.mp4", "/v/c.mp4", "/v/d.mp4"]);
});

test("shift+click without an anchor selects that clip and anchors it", () => {
  const s = range(NONE, clips, "/v/c.mp4");
  assert.deepEqual(paths(s), ["/v/c.mp4"]);
  assert.equal(s.anchor, "/v/c.mp4");
  assert.equal(range(NONE, clips, "/v/zzz.mp4"), NONE);
});

test("a range only covers the visible rows", () => {
  const visible = [clips[0], clips[3], clips[4]];
  const s = range(anchorAt(NONE, "/v/a.mp4"), visible, "/v/e.mp4");
  assert.deepEqual(paths(s), ["/v/a.mp4", "/v/d.mp4", "/v/e.mp4"]);
});

test("select all adds every visible clip and keeps hidden selected ones", () => {
  const hidden = { path: "/v/sub/x.mp4", size: 7 };
  let s = toggle(NONE, hidden);
  s = selectAll(s, clips);
  assert.equal(s.items.size, 6);
  assert.equal(totalSize(s), 1507);
});

test("the selection is by path, so a re-sort or a collapse does not change it", () => {
  const s = selectAll(NONE, clips);
  const resorted = [...clips].reverse();
  assert.deepEqual(paths(range(NONE, resorted, "/v/a.mp4")), ["/v/a.mp4"]);
  assert.equal(s.items.size, 5);
  assert.equal(totalSize(s), 1500);
});

test("clearing on a location change gives the empty selection", () => {
  const s = toggle(NONE, clips[1]);
  assert.equal(s.items.size, 1);
  assert.equal(NONE.items.size, 0);
  assert.equal(NONE.anchor, null);
});

test("the batch summary is data per file", () => {
  assert.equal(batchSummary(3, { kind: "size", mb: 10 }, null), "3 files · under 10 MB each");
  assert.equal(batchSummary(1, { kind: "copy" }, null), "1 file · stream copy");
  assert.equal(batchSummary(2, { kind: "quality", level: "high" }, [ok(5e6), ok(7e6)]), "2 files · ≈ 12.0 MB in all");
  assert.equal(batchSummary(2, { kind: "quality", level: "high" }, null), "2 files");
  const bad: PlanPreview = { summary: null, ext: null, command: null, error: "x" };
  assert.equal(batchSummary(2, { kind: "size", mb: 25 }, [ok(1), bad]), "2 files · under 25 MB each · 1 failing");
});

test("trashed clips leave the selection, and the anchor with them", () => {
  const s = range(anchorAt(NONE, "/v/b.mp4"), clips, "/v/d.mp4");
  const out = without(s, ["/v/b.mp4", "/v/x.mp4"]);
  assert.deepEqual(paths(out), ["/v/c.mp4", "/v/d.mp4"]);
  assert.equal(out.anchor, null);
  assert.equal(without(s, ["/v/zzz.mp4"]), s);
});
