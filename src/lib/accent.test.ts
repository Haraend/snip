import assert from "node:assert/strict";
import { test } from "node:test";
import { contrast, foregroundFor, hoverFor, luminance, normalizePref, parseHex, PRESETS, resolveAccent } from "./accent.ts";

test("parseHex accepts 3 and 6 digit forms, with or without #", () => {
  assert.equal(parseHex("#A43FB1"), "#a43fb1");
  assert.equal(parseHex("fff"), "#ffffff");
  assert.equal(parseHex(" #0af "), "#00aaff");
});

test("parseHex rejects junk", () => {
  for (const s of ["", "#12", "#12345", "#1234567", "#ggg", "red", "rgb(0,0,0)"]) assert.equal(parseHex(s), null, s);
});

test("luminance endpoints", () => {
  assert.equal(luminance("#000000"), 0);
  assert.ok(Math.abs(luminance("#ffffff") - 1) < 1e-9);
});

test("foreground is white on dark colours and near-black on light ones", () => {
  assert.equal(foregroundFor("#1a1b1e"), "#ffffff");
  assert.equal(foregroundFor("#a43fb1"), "#ffffff");
  assert.equal(foregroundFor("#e6e6e8"), "#0f1011");
  assert.equal(foregroundFor("#e0a02e"), "#0f1011");
});

test("hover moves away from the page: lighter in dark, darker in light", () => {
  assert.ok(luminance(hoverFor("#3e7bd8", "dark")) > luminance("#3e7bd8"));
  assert.ok(luminance(hoverFor("#3e7bd8", "light")) < luminance("#3e7bd8"));
  assert.equal(hoverFor("#e6e6e8", "dark").length, 7);
});

test("silver is near-white in dark and near-black in light", () => {
  const d = resolveAccent("silver", "dark");
  const l = resolveAccent("silver", "light");
  assert.ok(luminance(d.accent) > 0.7 && d.fg === "#0f1011");
  assert.ok(luminance(l.accent) < 0.05 && l.fg === "#ffffff");
});

test("custom colours and unknown values resolve", () => {
  assert.equal(resolveAccent("#ff0000", "dark").accent, "#ff0000");
  assert.equal(resolveAccent("nonsense", "dark").accent, resolveAccent("silver", "dark").accent);
});

test("normalizePref", () => {
  assert.equal(normalizePref(null), "silver");
  assert.equal(normalizePref("teal"), "teal");
  assert.equal(normalizePref("ABC"), "#aabbcc");
  assert.equal(normalizePref("x"), "silver");
});

test("preset table: unique ids, valid hex, silver first, purple is the old accent, readable text on every preset", () => {
  assert.equal(new Set(PRESETS.map((p) => p.id)).size, PRESETS.length);
  assert.equal(PRESETS[0].id, "silver");
  assert.equal(PRESETS.find((p) => p.id === "purple")?.hex, "#a43fb1");
  for (const p of PRESETS) {
    assert.equal(parseHex(p.hex), p.hex, p.id);
    for (const mode of ["dark", "light"] as const) {
      const a = resolveAccent(p.id, mode);
      assert.ok(contrast(a.accent, a.fg) >= 4, `${p.id} ${mode}`);
    }
  }
});
