import assert from "node:assert/strict";
import { test } from "node:test";
import type { ExportPrefs, Transition } from "./api.ts";
import { cycleStyle, DEFAULT_PREFS, DEFAULT_SETTINGS, effectCount, effectiveEffects, effectiveTransition, exportOptions, filesOptions, migratePrefs, sameSettings, settingsOf } from "./export-prefs.ts";
import { setSpeed, setVolume, toRanges } from "./segments.ts";

const live = { copy: false, tools: null };
const base = { start: 5, end: 15, audio: null, gpu: true };
const json = (x: unknown) => JSON.parse(JSON.stringify(x));
const xfade: Transition = { style: "crossfade", seconds: 0.8, scope: "videos" };
const withFx = (patch: Partial<ExportPrefs["effects"]>, t: Transition = xfade): ExportPrefs => ({ ...DEFAULT_PREFS, transition: t, effects: { ...DEFAULT_SETTINGS.effects, ...patch } });

test("old reelFade migrates: on is a crossfade of that length, off is a cut", () => {
  const on = migratePrefs({ reelFade: { on: true, seconds: 1.25 } } as Partial<ExportPrefs>);
  assert.deepEqual(on.transition, { style: "crossfade", seconds: 1.25, scope: "all" });
  assert.equal("reelFade" in on, false);
  const off = migratePrefs({ reelFade: { on: false, seconds: 2 } } as Partial<ExportPrefs>);
  assert.deepEqual(off.transition, { style: "cut", seconds: 2, scope: "all" });
  // New saved prefs win over the old field; nothing saved gets the defaults.
  assert.deepEqual(migratePrefs({ transition: { style: "zoom", seconds: 0.3, scope: "videos" }, reelFade: { on: true, seconds: 9 } } as Partial<ExportPrefs>).transition, { style: "zoom", seconds: 0.3, scope: "videos" });
  assert.deepEqual(migratePrefs(null).transition, DEFAULT_PREFS.transition);
  assert.deepEqual(migratePrefs({}).effects, DEFAULT_SETTINGS.effects);
});

test("migration fills the effects of older prefs and presets", () => {
  const old = { goal: { kind: "size", mb: 5 }, presets: [{ name: "x", settings: { ...settingsOf(DEFAULT_PREFS), effects: undefined } }] } as unknown as Partial<ExportPrefs>;
  const p = migratePrefs(old);
  assert.deepEqual(p.effects, DEFAULT_SETTINGS.effects);
  assert.deepEqual(p.presets[0].settings.effects, DEFAULT_SETTINGS.effects);
  assert.deepEqual(migratePrefs({ effects: { bars: true } } as Partial<ExportPrefs>).effects, { ...DEFAULT_SETTINGS.effects, bars: true });
});

test("effects are part of the settings, so of presets and of their comparison", () => {
  assert.equal(sameSettings(DEFAULT_PREFS, withFx({ bars: true })), false);
  assert.equal(sameSettings(withFx({}), DEFAULT_PREFS), true);
  assert.deepEqual(settingsOf(withFx({ pop: true })).effects.pop, true);
});

test("cycling skips unavailable styles and wraps both ways", () => {
  assert.equal(cycleStyle("cut", 1), "crossfade");
  assert.equal(cycleStyle("glitch", 1), "cut");
  assert.equal(cycleStyle("cut", -1), "glitch");
  assert.equal(cycleStyle("cut", 1, ["crossfade", "black"]), "flash");
  assert.equal(cycleStyle("cut", -1, ["glitch", "zoom"]), "whip");
  assert.equal(cycleStyle("flash", 1, ["whip", "zoom", "glitch"]), "cut");
  assert.equal(cycleStyle("crossfade", 1, ["crossfade", "black", "flash", "whip", "zoom", "glitch"]), "cut");
});

test("effects drop for stream copy and for what this build lacks", () => {
  const e = { fadeIn: 1, fadeOut: 2, bars: true, pop: true, sharpen: true, vertical: "blur" as const };
  assert.deepEqual(effectiveEffects(e, live), e);
  assert.deepEqual(effectiveEffects(e, { copy: true, tools: null }), DEFAULT_SETTINGS.effects);
  const part = effectiveEffects(e, { copy: false, tools: { unavailableEffects: ["sharpen", "fadeOut", "vertical"] } });
  assert.deepEqual(part, { fadeIn: 1, fadeOut: 0, bars: true, pop: true, sharpen: false, vertical: "off" });
  assert.equal(effectCount(e), 6);
  assert.equal(effectCount(DEFAULT_SETTINGS.effects), 0);
  assert.equal(effectCount({ ...DEFAULT_SETTINGS.effects, fadeIn: 0.5, vertical: "crop" }), 2);
});

test("transition: none for a cut, copy, an unavailable style or no length", () => {
  assert.deepEqual(effectiveTransition(xfade, live), xfade);
  assert.equal(effectiveTransition({ ...xfade, style: "cut" }, live), undefined);
  assert.equal(effectiveTransition(xfade, { copy: true, tools: null }), undefined);
  assert.equal(effectiveTransition(xfade, { copy: false, tools: { unavailableTransitions: ["crossfade"] } }), undefined);
  assert.equal(effectiveTransition({ ...xfade, seconds: 0 }, live), undefined);
  assert.equal(effectiveTransition(xfade, live, "all")?.scope, "all");
});

test("single export sends the active segment's speed and volume and the effects", () => {
  const seg = { start: 5, end: 15, speed: 0.5, volume: 0 };
  const o = json(exportOptions("single", withFx({ bars: true, fadeIn: 0.5 }), live, base, seg));
  assert.equal(o.playbackSpeed, 0.5);
  assert.equal(o.volume, 0);
  assert.equal(o.transition, undefined);
  assert.deepEqual(o.effects, { fadeIn: 0.5, fadeOut: 0, bars: true, pop: false, sharpen: false, vertical: "off" });
  assert.equal(o.speed, "balanced", "the encoder preset keeps its own key");
  const plain = json(exportOptions("single", DEFAULT_PREFS, live, base, { start: 5, end: 15 }));
  assert.equal(plain.playbackSpeed, 1);
  assert.equal(plain.volume, 1);
});

test("separate files send no playback fields in the options, the ranges carry them", () => {
  const s = setVolume(setSpeed({ list: [{ start: 0, end: 4 }, { start: 6, end: 9 }], active: 0 }, 1, 2), 0, 0.5);
  const o = json(exportOptions("separate", withFx({}), live, base));
  assert.equal(o.playbackSpeed, undefined);
  assert.equal(o.transition, undefined);
  assert.deepEqual(json(toRanges(s)), [{ start: 0, end: 4, volume: 0.5 }, { start: 6, end: 9, speed: 2 }]);
});

test("a join of one video's segments sends the transition with scope all; a reel keeps its scope", () => {
  const join = json(exportOptions("join", withFx({}), live, base));
  assert.deepEqual(join.transition, { style: "crossfade", seconds: 0.8, scope: "all" });
  const reel = json(exportOptions("reel", withFx({ pop: true }), live, base));
  assert.deepEqual(reel.transition, { style: "crossfade", seconds: 0.8, scope: "videos" });
  assert.equal(reel.effects.pop, true);
  assert.equal(json(exportOptions("reel", withFx({}, { ...xfade, style: "cut" }), live, base)).transition, undefined);
  assert.equal(json(exportOptions("reel", withFx({}), { copy: true, tools: null }, base)).transition, undefined);
});

test("whole-file exports send defaults for speed and volume", () => {
  const o = json(filesOptions(withFx({ sharpen: true }), live, true));
  assert.equal(o.playbackSpeed, 1);
  assert.equal(o.volume, 1);
  assert.equal(o.effects.sharpen, true);
  assert.equal(o.gpu, true);
  assert.equal(o.transition, undefined);
});
