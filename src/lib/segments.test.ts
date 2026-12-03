import assert from "node:assert/strict";
import { test } from "node:test";
import type { PlanPreview } from "./api.ts";
import { activate, add, batchEstimate, combinePreviews, describeEdit, fit, full, hit, MIN_SEG, move, parseLength, remove, resize, type Segments, setIn, setLength, setOut, step } from "./segments.ts";

const D = 100;
const seg = (list: [number, number][], active = 0): Segments => ({ list: list.map(([start, end]) => ({ start, end })), active });
const ranges = (s: Segments) => s.list.map((x) => [x.start, x.end]);

test("one full-length segment behaves like the old single selection", () => {
  const s = full(D);
  assert.deepEqual(ranges(setIn(s, 10, D)), [[10, 100]]);
  assert.deepEqual(ranges(setOut(s, 40, D)), [[0, 40]]);
  // In after out starts a new range to the end; out before in starts one from zero.
  assert.deepEqual(ranges(setIn(seg([[10, 20]]), 30, D)), [[30, 100]]);
  assert.deepEqual(ranges(setOut(seg([[30, 40]]), 5, D)), [[0, 5]]);
  // Nothing happens too close to either end.
  assert.equal(setIn(s, D - MIN_SEG / 2, D), s);
  assert.equal(setOut(s, MIN_SEG / 2, D), s);
  assert.deepEqual(ranges(resize(seg([[10, 20]]), "in", 25, D)), [[20 - MIN_SEG, 20]]);
  assert.deepEqual(ranges(resize(seg([[10, 20]]), "out", 5, D)), [[10, 10 + MIN_SEG]]);
  assert.deepEqual(ranges(resize(seg([[10, 20]]), "out", 500, D)), [[10, 100]]);
  assert.deepEqual(ranges(resize(seg([[10, 20]]), "in", -4, D)), [[0, 20]]);
});

test("in and out stop at the neighbours", () => {
  const s = seg([[10, 20], [40, 50], [70, 80]], 1);
  assert.deepEqual(ranges(setIn(s, 15, D)).at(1), [20, 50], "in inside the previous one is pushed to its end");
  assert.deepEqual(ranges(setOut(s, 75, D)).at(1), [40, 70], "out inside the next one stops at its start");
  assert.deepEqual(ranges(setIn(s, 45, D)).at(1), [45, 50]);
  assert.deepEqual(ranges(setIn(s, 55, D)).at(1), [55, 70], "past its own end it runs on to the next segment");
  assert.deepEqual(ranges(setOut(s, 30, D)).at(1), [20, 30], "before its own start it starts after the previous segment");
  assert.equal(setIn(s, 69.99, D), s, "no room before the next segment");
  assert.equal(setOut(s, 20.01, D), s);
  assert.deepEqual(ranges(resize(s, "in", 0, D)).at(1), [20, 50]);
  assert.deepEqual(ranges(resize(s, "out", 99, D)).at(1), [40, 70]);
  assert.deepEqual(ranges(resize(s, "in", 49.99, D)).at(1), [50 - MIN_SEG, 50]);
  // The last and first ones are bounded by the video.
  assert.deepEqual(ranges(resize(seg([[10, 20], [70, 80]], 1), "out", 200, D)).at(1), [70, 100]);
  assert.deepEqual(ranges(resize(seg([[10, 20], [70, 80]], 0), "in", -1, D)).at(0), [0, 20]);
});

test("add: after, between, before, and by splitting", () => {
  const s = seg([[10, 20], [60, 70]]);
  const between = add(s, 30, D);
  assert.deepEqual(ranges(between!), [[10, 20], [30, 60], [60, 70]]);
  assert.equal(between!.active, 1);
  const after = add(s, 80, D)!;
  assert.deepEqual(ranges(after), [[10, 20], [60, 70], [80, 100]]);
  assert.equal(after.active, 2);
  const before = add(s, 2, D)!;
  assert.deepEqual(ranges(before), [[2, 10], [10, 20], [60, 70]]);
  assert.equal(before.active, 0);
  // Inside a segment: split there.
  const split = add(full(D), 40, D)!;
  assert.deepEqual(ranges(split), [[0, 40], [40, 100]]);
  assert.equal(split.active, 1);
  // At a segment's end it is a new one; at its start or too close to an edge there is no room.
  assert.deepEqual(ranges(add(s, 20, D)!), [[10, 20], [20, 60], [60, 70]]);
  assert.equal(add(s, 10, D), null);
  assert.equal(add(s, 10.05, D), null);
  assert.equal(add(s, 19.95, D), null);
  assert.equal(add(s, 59.95, D), null);
  assert.equal(add(seg([[0, 10]]), 10 + MIN_SEG / 2, 10 + MIN_SEG), null, "the end of the video");
});

test("remove keeps one segment and a sensible active one", () => {
  const s = seg([[0, 10], [20, 30], [40, 50]], 1);
  assert.deepEqual(ranges(remove(s)), [[0, 10], [40, 50]]);
  assert.equal(remove(s).active, 1, "the next one takes its place");
  assert.equal(remove(seg([[0, 10], [20, 30], [40, 50]], 2)).active, 1, "the last one falls back to the previous");
  assert.equal(remove(s, 0).active, 0, "removing an earlier one keeps the same segment active");
  assert.deepEqual(ranges(remove(s, 0)), [[20, 30], [40, 50]]);
  assert.equal(remove(s, 2).active, 1);
  const one = full(D);
  assert.equal(remove(one), one);
  assert.equal(remove(s, 7), s);
});

test("activate, step and hit", () => {
  const s = seg([[0, 10], [20, 30], [40, 50]], 0);
  assert.equal(step(s, 1).active, 1);
  assert.equal(step(step(step(s, 1), 1), 1).active, 2, "no wrapping");
  assert.equal(step(s, -1), s);
  assert.equal(activate(s, 2).active, 2);
  assert.equal(activate(s, 9), s);
  assert.equal(hit(s, 25), 1);
  assert.equal(hit(s, 10), 0);
  assert.equal(hit(s, 15), -1);
  assert.equal(hit(s, 45), 2);
});

test("order stays by time whatever is done", () => {
  let s = full(D);
  for (const t of [50, 20, 80, 35, 65]) s = add(s, t, D) ?? s;
  s = setOut(s, 40, D);
  s = resize(s, "in", 3, D);
  const l = s.list;
  for (let i = 1; i < l.length; i++) assert.ok(l[i - 1].end <= l[i].start + 1e-9, JSON.stringify(l));
  assert.ok(l.every((x) => x.end - x.start >= MIN_SEG - 1e-9));
});

test("fit follows a changed duration", () => {
  assert.deepEqual(ranges(fit(seg([[0, 0]]), 12, 0)), [[0, 12]], "first known duration");
  assert.deepEqual(ranges(fit(seg([[0, 10]]), 9.5, 10)), [[0, 9.5]]);
  assert.deepEqual(ranges(fit(seg([[2, 5], [8, 10]], 1), 9.5, 10)), [[2, 5], [8, 9.5]]);
  assert.deepEqual(ranges(fit(seg([[2, 5], [8, 10]], 1), 6, 10)), [[2, 5]], "a segment past the end is dropped");
  assert.equal(fit(seg([[2, 5], [8, 10]], 1), 6, 10).active, 0);
  const s = seg([[1, 2]]);
  assert.equal(fit(s, 12, 12), s);
  assert.deepEqual(ranges(fit(seg([[8, 10]]), 5, 10)), [[0, 5]], "nothing left: one full segment");
});

const preview = (bytes: number | null, extra: Partial<PlanPreview> = {}): PlanPreview => ({
  summary: { action: "H.264", encoder: "CPU", width: 1280, height: 720, fps: 30, videoKbps: 1, audioKbps: 1, length: 5, estimatedBytes: bytes, estimateExact: true, copyFits: false, copyBytes: null },
  ext: "mp4",
  command: `ffmpeg ${bytes}`,
  error: null,
  ...extra,
});

test("several files make one preview and one size line", () => {
  const list = [preview(4_100_000), preview(9_600_000), preview(2_000_000)];
  const c = combinePreviews(list);
  assert.equal(c.summary?.estimatedBytes, 9_600_000);
  assert.equal(c.command, "ffmpeg 4100000\nffmpeg 9600000\nffmpeg 2000000");
  assert.equal(batchEstimate(list), "3 files · ≈ 4.1 / 9.6 / 2.0 MB");
  assert.equal(batchEstimate([...list, preview(1_000_000)]), "4 files · up to ≈ 9.6 MB");
  assert.equal(batchEstimate([preview(null), preview(1)]), null);
  const bad = combinePreviews([preview(1), preview(null, { summary: null, command: null, error: "Select a longer range" })]);
  assert.equal(bad.error, "File 2: Select a longer range");
  assert.equal(bad.summary, null);
});

test("move keeps the length and stops at the video and the neighbours", () => {
  const s = seg([[10, 20], [40, 50], [70, 80]], 1);
  assert.deepEqual(ranges(move(s, 1, 5, D)).at(1), [45, 55]);
  assert.deepEqual(ranges(move(s, 1, -5, D)).at(1), [35, 45]);
  assert.deepEqual(ranges(move(s, 1, -100, D)).at(1), [20, 30], "stops at the previous segment's end");
  assert.deepEqual(ranges(move(s, 1, 100, D)).at(1), [60, 70], "stops at the next segment's start");
  assert.deepEqual(ranges(move(seg([[10, 20]]), 0, -50, D)), [[0, 10]]);
  assert.deepEqual(ranges(move(seg([[10, 20]]), 0, 500, D)), [[90, 100]]);
  assert.equal(move(s, 1, 0, D), s);
  const atStart = seg([[0, 10]]);
  assert.equal(move(atStart, 0, -3, D), atStart);
  assert.equal(move(s, 7, 1, D), s);
  assert.equal(move(s, 1, Number.NaN, D), s);
});

test("move works on inactive segments and on empty ones", () => {
  const s = seg([[10, 20], [40, 50]], 1);
  const m = move(s, 0, 5, D);
  assert.deepEqual(ranges(m), [[15, 25], [40, 50]]);
  assert.equal(m.active, 1);
  assert.deepEqual(ranges(move(seg([[30, 30]]), 0, 4, D)), [[34, 34]]);
  assert.deepEqual(ranges(move(seg([[30, 30]]), 0, 400, D)), [[100, 100]]);
  const tight = seg([[0, 10], [10, 20], [20, 30]]);
  assert.equal(move(tight, 1, 3, D), tight, "no room either way");
});

test("setLength keeps the start, shifting it back when needed", () => {
  const s = seg([[10, 20], [40, 50]], 0);
  assert.deepEqual(ranges(setLength(s, 0, 5, D)).at(0), [10, 15]);
  assert.deepEqual(ranges(setLength(s, 0, 25, D)).at(0), [10, 35]);
  assert.deepEqual(ranges(setLength(s, 0, 35, D)).at(0), [5, 40], "the next segment is in the way: the start moves back");
  assert.deepEqual(ranges(setLength(s, 0, 90, D)).at(0), [0, 40], "cannot fit: the longest that does");
  assert.deepEqual(ranges(setLength(seg([[80, 90]]), 0, 30, D)), [[70, 100]]);
  assert.deepEqual(ranges(setLength(seg([[80, 90]]), 0, 500, D)), [[0, 100]]);
  const mid = seg([[10, 20], [30, 40], [60, 70]], 1);
  assert.deepEqual(ranges(setLength(mid, 1, 100, D)).at(1), [20, 60]);
  assert.deepEqual(ranges(setLength(s, 0, 0, D)).at(0), [10, 10 + MIN_SEG]);
  assert.equal(setLength(s, 0, 10, D), s);
  assert.equal(setLength(s, 0, Number.NaN, D), s);
});

test("parseLength reads seconds and clock times", () => {
  assert.equal(parseLength("10"), 10);
  assert.equal(parseLength(" 10.5 "), 10.5);
  assert.equal(parseLength("10,5"), 10.5);
  assert.equal(parseLength("1:30"), 90);
  assert.equal(parseLength("0:07.5"), 7.5);
  assert.equal(parseLength("1:02:03"), 3723);
  assert.equal(parseLength(".5"), 0.5);
  for (const bad of ["", "abc", "0", "-3", "1:2:3:4", "1:", ":30", "1e3", "5s"]) assert.equal(parseLength(bad), null, bad);
});

// ---------- speed and volume ----------

import { isAltered, outLength, setSpeed, setVolume, SPEEDS, speedOf, stepSpeed, toggleMute, toRanges, volumeOf } from "./segments.ts";

test("speed and volume default to 1 and are kept off the segment while they are", () => {
  const s = seg([[10, 20], [30, 40]], 1);
  assert.equal(speedOf(s.list[0]), 1);
  assert.equal(volumeOf(s.list[0]), 1);
  const slow = setSpeed(s, 1, 0.5);
  assert.deepEqual(slow.list[1], { start: 30, end: 40, speed: 0.5 });
  assert.equal(setSpeed(slow, 1, 0.5), slow);
  assert.deepEqual(setSpeed(slow, 1, 1).list[1], { start: 30, end: 40 });
  assert.equal(setSpeed(s, 1, 1), s);
  assert.equal(setSpeed(s, 1, 99).list[1].speed, 4);
  assert.equal(setSpeed(s, 1, 0.01).list[1].speed, 0.25);
  assert.equal(setSpeed(s, 7, 2), s);
  assert.equal(setSpeed(s, 1, Number.NaN), s);
  assert.equal(setVolume(s, 0, 5).list[0].volume, 2);
  assert.equal(setVolume(s, 0, -1).list[0].volume, 0);
  assert.equal(setVolume(s, 0, 1), s);
});

test("outLength and isAltered", () => {
  assert.equal(outLength({ start: 0, end: 10, speed: 0.5 }), 20);
  assert.equal(outLength({ start: 0, end: 10, speed: 4 }), 2.5);
  assert.equal(outLength({ start: 0, end: 10 }), 10);
  assert.equal(isAltered({ start: 0, end: 1 }), false);
  assert.equal(isAltered({ start: 0, end: 1, volume: 0 }), true);
  assert.equal(isAltered({ start: 0, end: 1, speed: 2 }), true);
});

test("stepSpeed walks the list and stops at its ends", () => {
  let s = seg([[0, 10]]);
  const seen = [1];
  for (let i = 0; i < 6; i++) {
    s = stepSpeed(s, 1);
    seen.push(speedOf(s.list[0]));
  }
  assert.deepEqual(seen, [1, 1.5, 2, 4, 4, 4, 4]);
  assert.equal(stepSpeed(s, 1), s);
  for (let i = 0; i < 9; i++) s = stepSpeed(s, -1);
  assert.equal(speedOf(s.list[0]), SPEEDS[0]);
  // From a speed between two steps (typed elsewhere) it goes to the next step in that direction.
  assert.equal(speedOf(stepSpeed(setSpeed(seg([[0, 10]]), 0, 1.2), 1).list[0]), 1.5);
  assert.equal(speedOf(stepSpeed(setSpeed(seg([[0, 10]]), 0, 1.2), -1).list[0]), 1);
});

test("mute toggles the active segment only", () => {
  const s = seg([[0, 10], [20, 30]], 1);
  const m = toggleMute(s);
  assert.equal(m.list[1].volume, 0);
  assert.equal(m.list[0].volume, undefined);
  assert.deepEqual(toggleMute(m).list[1], { start: 20, end: 30 });
});

test("speed and volume travel with split, move, length, resize and fit", () => {
  const base = setVolume(setSpeed(seg([[10, 30]]), 0, 0.5), 0, 0.5);
  const props = { speed: 0.5, volume: 0.5 };
  const split = add(base, 20, D);
  assert.ok(split);
  assert.deepEqual(split.list.map((x) => [x.start, x.end, x.speed, x.volume]), [[10, 20, 0.5, 0.5], [20, 30, 0.5, 0.5]]);
  assert.deepEqual(move(base, 0, 5, D).list[0], { start: 15, end: 35, ...props });
  assert.deepEqual(setLength(base, 0, 5, D).list[0], { start: 10, end: 15, ...props });
  assert.deepEqual(setIn(base, 12, D).list[0], { start: 12, end: 30, ...props });
  assert.deepEqual(setOut(base, 25, D).list[0], { start: 10, end: 25, ...props });
  assert.deepEqual(resize(base, "out", 40, D).list[0], { start: 10, end: 40, ...props });
  assert.deepEqual(fit(base, 25, D).list[0], { start: 10, end: 25, ...props });
  // A new segment in a gap starts at the defaults.
  assert.deepEqual(add(base, 50, D)?.list[1], { start: 50, end: 100 });
});

test("toRanges sends speed and volume only where they are not 1", () => {
  const s = setVolume(setSpeed(seg([[0, 5], [10, 15], [20, 25]]), 0, 2), 1, 0);
  assert.deepEqual(JSON.parse(JSON.stringify(toRanges(s))), [{ start: 0, end: 5, speed: 2 }, { start: 10, end: 15, volume: 0 }, { start: 20, end: 25 }]);
});

test("describeEdit names what changed", () => {
  const a = seg([[0, 10], [20, 30]]);
  assert.equal(describeEdit(a, activate(a, 1)), null);
  assert.equal(describeEdit(a, a), null);
  assert.deepEqual(describeEdit(a, add(a, 40, D)!), { kind: "add", label: "add segment", target: 2 });
  assert.equal(describeEdit(a, remove(a, 0))?.kind, "remove");
  assert.deepEqual(describeEdit(a, move(a, 0, 2, D)), { kind: "move", label: "move segment", target: 0 });
  assert.deepEqual(describeEdit(a, setOut(a, 5, D)), { kind: "trim", label: "trim segment", target: 0 });
  assert.equal(describeEdit(a, setSpeed(a, 1, 2))?.kind, "speed");
  assert.equal(describeEdit(a, setVolume(a, 0, 0))?.kind, "volume");
  assert.equal(describeEdit(a, seg([[1, 11], [21, 31]]))?.kind, "edit");
});
