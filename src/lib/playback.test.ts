import assert from "node:assert/strict";
import { test } from "node:test";
import { type Clock, directDuration, isBuffered, liveHeight, originOf, seekAction, toSource, toVideo } from "./playback.ts";

const direct: Clock = { mode: "direct", origin: 0, streamStart: 0 };
const live = (streamStart: number): Clock => ({ mode: "live", origin: 0, streamStart });

test("direct: source time equals video time, shifted by the origin", () => {
  assert.equal(toSource(direct, 12.5), 12.5);
  const offset: Clock = { mode: "direct", origin: 3, streamStart: 0 };
  assert.equal(toSource(offset, 5), 2);
  assert.equal(toVideo(offset, 2), 5);
});

test("live: position is stream start plus element time, and round-trips", () => {
  const c = live(42);
  assert.equal(toSource(c, 0), 42);
  assert.equal(toSource(c, 7.25), 49.25);
  for (const t of [42, 50.5, 1000]) assert.equal(toSource(c, toVideo(c, t)), t);
});

test("live seeks inside the buffer are plain seeks, others reload", () => {
  const c = live(10);
  const buffered = [{ start: 0, end: 8 }];
  assert.equal(seekAction(c, 12, buffered), "seek");
  assert.equal(seekAction(c, 10, buffered), "seek");
  assert.equal(seekAction(c, 9, buffered), "reload", "before the stream start");
  assert.equal(seekAction(c, 40, buffered), "reload", "past the buffer");
  assert.equal(seekAction(c, 17.9, buffered), "reload", "at the very edge of the buffer");
  assert.equal(seekAction(c, 12, []), "reload", "nothing buffered");
  assert.equal(seekAction(direct, 500, []), "seek");
});

test("buffered ranges with gaps", () => {
  const r = [{ start: 0, end: 4 }, { start: 10, end: 20 }];
  assert.ok(isBuffered(r, 2) && isBuffered(r, 12));
  assert.ok(!isBuffered(r, 6) && !isBuffered(r, -1));
});

test("origin and duration for files with a start offset", () => {
  assert.equal(originOf([{ start: 0, end: 10 }]), 0);
  assert.equal(originOf([{ start: 2.5, end: 12.5 }]), 2.5);
  assert.equal(originOf([]), 0);
  assert.equal(directDuration(12.5, 2.5), 10);
  assert.equal(directDuration(Infinity, 0), 0);
});

test("live preview height is the short side, at most 720", () => {
  assert.equal(liveHeight({ width: 2560, height: 1440 }), 720);
  assert.equal(liveHeight({ width: 1080, height: 1920 }), 720);
  assert.equal(liveHeight({ width: 640, height: 360 }), 360);
});
