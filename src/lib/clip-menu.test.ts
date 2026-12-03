import assert from "node:assert/strict";
import { test } from "node:test";
import { clipMenu, destinations, moveResult, trashQuestion } from "./clip-menu.ts";

const ctx = { canTrash: true, ready: true, inReel: () => false };
const t = (n: number) => Array.from({ length: n }, (_, i) => ({ path: `/v/${i}.mp4`, size: 64_000_000 }));
const ids = (groups: { id: string }[][]) => groups.map((g) => g.map((i) => i.id).join(","));

test("one clip: open, reel and queue, file actions, trash, in groups without headings", () => {
  const m = clipMenu(t(1), ctx);
  assert.equal(m.header, null);
  assert.deepEqual(ids(m.groups), ["open,player", "reel,queue", "rename,copyFile,copyPath,reveal,move", "trash"]);
  assert.equal(m.groups[3][0].danger, true);
  assert.deepEqual(m.groups[2][0].keys, ["F2"]);
});

test("several clips: a data header and the bulk items only", () => {
  const m = clipMenu(t(5), ctx);
  assert.equal(m.header, "5 clips · 320 MB");
  assert.deepEqual(ids(m.groups), ["reel,queue", "copyFile,copyPath,move", "trash"]);
  assert.equal(m.groups[1][0].label, "Copy files");
});

test("items that cannot act say why", () => {
  const m = clipMenu(t(2), { canTrash: false, ready: false, inReel: () => true });
  const by = Object.fromEntries(m.groups.flat().map((i) => [i.id, i.why]));
  assert.equal(by.trash, "Only in Exports");
  assert.equal(by.queue, "ffmpeg isn't ready");
  assert.equal(by.reel, "All already in the reel");
  assert.equal(by.move, undefined);
  const some = clipMenu(t(2), { ...ctx, inReel: (p) => p.endsWith("0.mp4") });
  assert.equal(some.groups[0][0].why, null);
});

test("the trash question and the move toast", () => {
  assert.equal(trashQuestion(5), "Move 5 clips to the trash?");
  assert.deepEqual(moveResult(5, 0, 0, "Apex"), { text: "Moved 5 clips to Apex", ok: true });
  assert.deepEqual(moveResult(1, 2, 0, "Apex"), { text: "Moved 1 clip to Apex · 2 names already in Apex", ok: false });
  assert.equal(moveResult(0, 0, 0, "Apex").text, "Nothing to move");
});

test("destinations: places first, loaded subfolders under their parent, no repeats", () => {
  const nodes = { "/a": { folders: [{ path: "/a/x", name: "x" }, { path: "/a/y", name: "y" }] }, "/a/x": { folders: [{ path: "/a/x/z", name: "z" }] } };
  assert.deepEqual(
    destinations(["/a", "/b", "/a"], nodes).map((d) => `${d.depth}:${d.name}`),
    ["0:a", "1:x", "2:z", "1:y", "0:b"],
  );
});
