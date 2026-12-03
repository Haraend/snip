import assert from "node:assert/strict";
import { test } from "node:test";
import type { ExportPrefs, Transition } from "./api.ts";
import { aspectFrame, BUILTIN_PRESETS, cycleAspect, cycleStyle, DEFAULT_PREFS, DEFAULT_SETTINGS, effectCount, effectiveEffects, effectiveTransition, exportOptions, filesOptions, frameApplies, isLossless, LOSSLESS, migratePrefs, outputFrame, parseAspect, resolvedFps, resolvedResolution, sameSettings, settingsOf, tickedCount, trackSummary, withAspect } from "./export-prefs.ts";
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
  const e = { fadeIn: 1, fadeOut: 2, bars: true, pop: true, sharpen: true, aspect: "9:16", fill: "blur" as const, frame: DEFAULT_SETTINGS.effects.frame };
  assert.deepEqual(effectiveEffects(e, live), e);
  assert.deepEqual(effectiveEffects(e, { copy: true, tools: null }), DEFAULT_SETTINGS.effects);
  const part = effectiveEffects(e, { copy: false, tools: { unavailableEffects: ["sharpen", "fadeOut", "aspect"] } });
  assert.deepEqual(part, { fadeIn: 1, fadeOut: 0, bars: true, pop: true, sharpen: false, aspect: null, fill: "blur", frame: DEFAULT_SETTINGS.effects.frame });
  assert.equal(effectCount(e), 5, "the aspect ratio is a Video tab setting and does not count");
  assert.equal(effectCount(DEFAULT_SETTINGS.effects), 0);
  assert.equal(effectCount({ ...DEFAULT_SETTINGS.effects, fadeIn: 0.5, aspect: "1:1" }), 1);
  assert.equal(effectiveEffects({ ...e, aspect: "9:1" }, live).aspect, null, "outside 4:1 to 1:4");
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
  assert.deepEqual(o.effects, { fadeIn: 0.5, fadeOut: 0, bars: true, pop: false, sharpen: false, aspect: null, fill: "crop", frame: DEFAULT_SETTINGS.effects.frame });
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

test("an old vertical setting becomes a 9:16 aspect with that fill, in the prefs and in presets", () => {
  const old = { effects: { bars: true, vertical: "blur" } } as unknown as Partial<ExportPrefs>;
  const p = migratePrefs(old);
  assert.deepEqual(p.effects, { ...DEFAULT_SETTINGS.effects, bars: true, aspect: "9:16", fill: "blur" });
  assert.equal("vertical" in p.effects, false);
  assert.equal(migratePrefs({ effects: { vertical: "crop" } } as unknown as Partial<ExportPrefs>).effects.fill, "crop");
  assert.equal(migratePrefs({ effects: { vertical: "crop" } } as unknown as Partial<ExportPrefs>).effects.aspect, "9:16");
  const off = migratePrefs({ effects: { vertical: "off" } } as unknown as Partial<ExportPrefs>);
  assert.deepEqual(off.effects, DEFAULT_SETTINGS.effects);
  const withPreset = migratePrefs({ presets: [{ name: "x", settings: { ...settingsOf(DEFAULT_PREFS), effects: { vertical: "crop" } } }] } as unknown as Partial<ExportPrefs>);
  assert.equal(withPreset.presets[0].settings.effects.aspect, "9:16");
  assert.equal("vertical" in withPreset.presets[0].settings.effects, false);
  assert.equal(withPreset.presets[0].settings.audioMode, "mix");
  assert.equal(migratePrefs({ effects: { aspect: "1:1", vertical: "blur" } } as unknown as Partial<ExportPrefs>).effects.aspect, "1:1", "a new aspect wins");
});

test("defaults: no aspect, crop fill, mix; settings carry no stale keys", () => {
  assert.equal(DEFAULT_SETTINGS.effects.aspect, null);
  assert.equal(DEFAULT_SETTINGS.effects.fill, "crop");
  assert.equal(DEFAULT_SETTINGS.audioMode, "mix");
  assert.equal(migratePrefs({ audioMode: "separate" } as Partial<ExportPrefs>).audioMode, "separate");
  const stale = { ...DEFAULT_PREFS, effects: { ...DEFAULT_SETTINGS.effects, vertical: "crop" } } as unknown as ExportPrefs;
  assert.equal("vertical" in settingsOf(stale).effects, false);
  assert.equal(sameSettings(DEFAULT_PREFS, { ...DEFAULT_PREFS, audioMode: "separate" }), false);
  assert.equal(sameSettings(DEFAULT_PREFS, withFx({ aspect: "16:9" })), false);
});

test("presets are the size goals and Visually lossless; the default goal stays 10", () => {
  assert.deepEqual(BUILTIN_PRESETS.map((p) => p.settings.goal), [...[8, 10, 20, 50, 500].map((mb) => ({ kind: "size", mb })), { kind: "crf", value: 16 }]);
  assert.deepEqual(BUILTIN_PRESETS.map((p) => p.name), ["Under 8 MB", "Under 10 MB", "Under 20 MB", "Under 50 MB", "Under 500 MB", "Visually lossless"]);
  const lossless = BUILTIN_PRESETS[5].settings;
  assert.deepEqual([lossless.resolution, lossless.fps], ["source", "source"]);
  assert.equal(isLossless(lossless), true);
  assert.equal(isLossless({ ...lossless, fps: "30" }), false);
  assert.equal(isLossless({ ...lossless, width: 640 }), false);
  assert.equal(isLossless({ ...lossless, goal: { kind: "crf", value: 18 } }), false);
  assert.equal(isLossless(DEFAULT_SETTINGS), false);
  assert.deepEqual(LOSSLESS.goal, { kind: "crf", value: 16 });
  assert.deepEqual(DEFAULT_SETTINGS.goal, { kind: "size", mb: 10 });
});

test("aspect parsing: positive numbers, decimals, limits 4:1 to 1:4", () => {
  assert.deepEqual(parseAspect("16:9"), { w: 16, h: 9 });
  assert.deepEqual(parseAspect("2.39:1"), { w: 2.39, h: 1 });
  assert.deepEqual(parseAspect("4:1"), { w: 4, h: 1 });
  assert.deepEqual(parseAspect("1:4"), { w: 1, h: 4 });
  for (const bad of ["", null, "16", "16:", "0:1", "1:0", "-1:1", "5:1", "1:5", "a:b", "1:1:1"]) assert.equal(parseAspect(bad), null, String(bad));
});

test("cycling the aspect goes through the presets, wraps, and takes a custom shape to either end", () => {
  assert.equal(cycleAspect(null, 1), "16:9");
  assert.equal(cycleAspect("9:16", 1), null);
  assert.equal(cycleAspect(null, -1), "9:16");
  assert.equal(cycleAspect("16:9", -1), null);
  assert.equal(cycleAspect("2.39:1", 1), null);
  assert.equal(cycleAspect("2.39:1", -1), "9:16");
});

test("frame after the aspect step: crop is the largest even box inside, blur keeps the short side and caps the long one", () => {
  const hd = { w: 1920, h: 1080 };
  assert.deepEqual(aspectFrame(hd, null, "crop"), hd);
  assert.deepEqual(aspectFrame(hd, "16:9", "crop"), hd);
  assert.deepEqual(aspectFrame(hd, "1:1", "crop"), { w: 1080, h: 1080 });
  assert.deepEqual(aspectFrame(hd, "9:16", "crop"), { w: 607 & ~1, h: 1080 });
  assert.deepEqual(aspectFrame(hd, "21:9", "crop"), { w: 1920, h: 822 });
  assert.deepEqual(aspectFrame({ w: 2560, h: 1440 }, "4:3", "crop"), { w: 1920, h: 1440 });
  assert.deepEqual(aspectFrame(hd, "9:16", "blur"), { w: 1080, h: 1920 });
  assert.deepEqual(aspectFrame(hd, "1:1", "blur"), { w: 1080, h: 1080 });
  assert.deepEqual(aspectFrame(hd, "21:9", "blur"), { w: 1920, h: 822 });
  assert.deepEqual(aspectFrame({ w: 1080, h: 1920 }, "16:9", "blur"), { w: 1920, h: 1080 });
  assert.deepEqual(aspectFrame(hd, "16:9", "blur"), hd);
  assert.deepEqual(aspectFrame(hd, "nonsense", "blur"), hd);
});

test("outputFrame applies crop and rotation first, then the aspect", () => {
  const probe = { video: { width: 1920, height: 1080, rotation: 0, fps: 30 } } as unknown as Parameters<typeof outputFrame>[0];
  const s = { ...DEFAULT_SETTINGS, effects: { ...DEFAULT_SETTINGS.effects, aspect: "1:1" } };
  assert.deepEqual(outputFrame(probe, s), { w: 1080, h: 1080 });
  assert.deepEqual(outputFrame(probe, { ...s, rotate: 90 }), { w: 1080, h: 1080 });
  assert.deepEqual(outputFrame(probe, { ...s, effects: { ...s.effects, aspect: "16:9" }, rotate: 90 }), { w: 1080, h: 606 });
  assert.equal(outputFrame(null, s), null);
});

test("track summary names the mode only for several tracks", () => {
  assert.equal(trackSummary(3, [0, 1], "mix"), "Tracks 1+2 · mixed");
  assert.equal(trackSummary(2, [0, 1], "separate"), "All tracks · separate");
  assert.equal(trackSummary(3, [1], "separate"), "Track 2");
  assert.equal(trackSummary(3, [0, 1]), "Tracks 1+2");
  assert.equal(trackSummary(3, [0, 2], "separate", true), "1+3 · separate");
  assert.equal(trackSummary(2, [0, 1], "mix", true), "All · mixed");
  assert.equal(trackSummary(3, [1], "mix", true), "Track 2");
  assert.equal(trackSummary(2, [], "mix"), "No audio");
  assert.equal(tickedCount(2, [0, 1, 5, 1]), 2);
});

test("Auto resolves to what the plan chose", () => {
  const s = { width: 1280, height: 720, fps: 29.97 } as Parameters<typeof resolvedFps>[0];
  assert.equal(resolvedResolution(s), "720p");
  assert.equal(resolvedResolution({ width: 720, height: 1280 } as Parameters<typeof resolvedFps>[0]), "720p");
  assert.equal(resolvedFps(s), "29.97 fps");
  assert.equal(resolvedResolution(undefined), null);
  assert.equal(resolvedFps({ fps: null } as Parameters<typeof resolvedFps>[0]), null);
});

test("the crop frame: old prefs are centred, the frame is kept by settings and presets, zoom shrinks the result", () => {
  const old = migratePrefs({ effects: { aspect: "1:1", fill: "crop" } } as unknown as Partial<ExportPrefs>);
  assert.deepEqual(old.effects.frame, { x: 0.5, y: 0.5, zoom: 1 });
  const odd = migratePrefs({ effects: { aspect: "1:1", frame: { x: 3, y: -1, zoom: 20 } } } as unknown as Partial<ExportPrefs>);
  assert.deepEqual(odd.effects.frame, { x: 1, y: 0, zoom: 8 });
  const moved = { ...DEFAULT_PREFS, effects: { ...DEFAULT_PREFS.effects, aspect: "1:1", frame: { x: 0.2, y: 0.5, zoom: 2 } } };
  assert.deepEqual(settingsOf(moved).effects.frame, { x: 0.2, y: 0.5, zoom: 2 });
  assert.equal(sameSettings(DEFAULT_PREFS, moved), false);
  assert.deepEqual(effectiveEffects(moved.effects, { copy: false, tools: null }).frame, { x: 0.2, y: 0.5, zoom: 2 });
  assert.deepEqual(aspectFrame({ w: 1920, h: 1080 }, "1:1", "crop", 2), { w: 540, h: 540 });
  assert.deepEqual(aspectFrame({ w: 1920, h: 1080 }, "1:1", "blur", 2), { w: 1080, h: 1080 });
  const probe = { duration: 1, startTime: 0, format: "mp4", size: 1, bitrate: null, audio: [], video: { codec: "h264", width: 1920, height: 1080, fps: 30, pixFmt: "yuv420p", rotation: 0, bitrate: null } };
  assert.deepEqual(outputFrame(probe, moved), { w: 540, h: 540 });
});

test("a new aspect keeps the frame's place and resets its zoom", () => {
  const e = { ...DEFAULT_SETTINGS.effects, aspect: "1:1", frame: { x: 0.2, y: 0.7, zoom: 3 } };
  assert.deepEqual(withAspect(e, "9:16").frame, { x: 0.2, y: 0.7, zoom: 1 });
  assert.equal(withAspect(e, null).aspect, null);
});

test("the frame is drawn for a crop to a shape, not for stream copy, audio, blur or the source shape", () => {
  const on = { ...DEFAULT_SETTINGS.effects, aspect: "1:1" };
  const caps = { copy: false, tools: null };
  assert.equal(frameApplies(on, caps, "mp4-h264"), true);
  assert.equal(frameApplies(on, caps, "gif"), true);
  assert.equal(frameApplies(on, { ...caps, copy: true }, "mp4-h264"), false);
  assert.equal(frameApplies(on, caps, "mp3"), false);
  assert.equal(frameApplies({ ...on, fill: "blur" }, caps, "mp4-h264"), false);
  assert.equal(frameApplies({ ...on, aspect: null }, caps, "mp4-h264"), false);
  assert.equal(frameApplies(on, { copy: false, tools: { unavailableTransitions: [], unavailableEffects: ["aspect"] } }, "mp4-h264"), false);
});
