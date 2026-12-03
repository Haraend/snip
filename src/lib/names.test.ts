import assert from "node:assert/strict";
import { test } from "node:test";
import { fileName, inFolder, nameProblem, parentOf, renamed, sibling, splitName } from "./names.ts";

test("the extension is the last dot, not a leading one", () => {
  assert.deepEqual(splitName("clip.final.mp4"), { stem: "clip.final", ext: ".mp4" });
  assert.deepEqual(splitName("noext"), { stem: "noext", ext: "" });
  assert.deepEqual(splitName(".hidden"), { stem: ".hidden", ext: "" });
});

test("names follow Windows' rules", () => {
  for (const ok of ["clip.mp4", "a b (1).mkv", "ü.mov", "console.mp4", "a.b.c"]) assert.equal(nameProblem(ok), null, ok);
  for (const bad of ["", "  ", "a<b", "a:b", 'a"b', "a/b", "a\\b", "a|b", "a?b", "a*b", "a\tb", "x.", "x ", " x", "CON", "nul.mp4", "Com1.txt", "a".repeat(256)])
    assert.notEqual(nameProblem(bad), null, JSON.stringify(bad));
});

test("an edited stem keeps the extension and is checked as a whole", () => {
  assert.deepEqual(renamed("a.mp4", "b"), { name: "b.mp4" });
  assert.deepEqual(renamed("a.mp4", "CON"), { problem: "CON is reserved by Windows" });
  assert.deepEqual(renamed("a.mp4", "x."), { name: "x..mp4" });
  assert.deepEqual(renamed("a.mp4", " "), { problem: "The name is empty" });
});

test("path pieces with either separator", () => {
  assert.equal(fileName("C:\\v\\a.mp4"), "a.mp4");
  assert.equal(sibling("/v/a.mp4", "b.mp4"), "/v/b.mp4");
  assert.equal(sibling("C:\\v\\a.mp4", "b.mp4"), "C:\\v\\b.mp4");
  assert.equal(parentOf("/v/a.mp4"), "/v");
  assert.equal(parentOf("C:\\v\\a.mp4"), "C:\\v");
  assert.equal(inFolder("/v/a.mp4", "/w/"), "/w/a.mp4");
  assert.equal(inFolder("C:\\v\\a.mp4", "D:\\w"), "D:\\w\\a.mp4");
});
