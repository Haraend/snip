import assert from "node:assert/strict";
import { test } from "node:test";
import { cropBox, describeFrame, displaySize, FRAME_DEFAULT, frameGeometry, guideLines, isCentred, moveFrame, nudgeFrame, orient, pictureRect, resizeFrame, snapFrame, zoomedBox, zoomFrame } from "./frame.ts";

const none = { crop: null, rotate: 0, flipH: false, flipV: false };
const hd = { w: 1920, h: 1080 };
const square = { w: 1, h: 1 };
const f = (x: number, y: number, zoom = 1) => ({ x, y, zoom });

test("pictureRect: letterboxes a wide picture in a tall box and the reverse", () => {
  assert.deepEqual(pictureRect({ w: 800, h: 800 }, hd), { x: 0, y: (800 - 450) / 2, w: 800, h: 450 });
  assert.deepEqual(pictureRect({ w: 1600, h: 450 }, hd), { x: (1600 - 800) / 2, y: 0, w: 800, h: 450 });
  assert.deepEqual(pictureRect({ w: 960, h: 540 }, hd), { x: 0, y: 0, w: 960, h: 540 });
});
test("pictureRect: has no picture before sizes are known", () => {
  assert.equal(pictureRect({ w: 0, h: 0 }, hd).w, 0);
  assert.equal(pictureRect({ w: 800, h: 600 }, { w: 0, h: 0 }).w, 0);
});

test("cropBox: is ffmpeg's centre by default and on even pixels once placed", () => {
  assert.deepEqual(cropBox(hd, square, FRAME_DEFAULT), { x: 420, y: 0, w: 1080, h: 1080 });
  assert.deepEqual(cropBox(hd, square, f(0, 0)), { x: 0, y: 0, w: 1080, h: 1080 });
  assert.deepEqual(cropBox(hd, square, f(1, 1)), { x: 840, y: 0, w: 1080, h: 1080 });
  assert.equal(cropBox(hd, square, f(0.33, 0.5)).x, 278);
});
test("cropBox: divides the box by the zoom and keeps it inside", () => {
  assert.deepEqual(cropBox(hd, square, f(0.5, 0.5, 2)), { x: 690, y: 270, w: 540, h: 540 });
  assert.deepEqual(cropBox(hd, square, f(1, 1, 2)), { x: 1380, y: 540, w: 540, h: 540 });
  assert.deepEqual(cropBox(hd, { w: 9, h: 16 }, f(0, 1, 2)), { x: 0, y: 540, w: 302, h: 540 });
});
test("cropBox: clamps zoom and position, and keeps 16 px", () => {
  assert.deepEqual(cropBox(hd, square, f(-2, 9, 0.1)), { x: 0, y: 0, w: 1080, h: 1080 });
  assert.deepEqual(zoomedBox(hd, square, 99), { w: 134, h: 134 });
  assert.deepEqual(zoomedBox({ w: 100, h: 100 }, square, 8), { w: 16, h: 16 });
  assert.deepEqual(zoomedBox({ w: 64, h: 114 }, { w: 9, h: 16 }, 8), { w: 16, h: 28 });
});

const d = { w: 200, h: 100 };
test("orient: maps the source corners through crop, rotation and flips", () => {
  assert.deepEqual(orient(d, none).toFinal({ x: 10, y: 20 }), { x: 10, y: 20 });
  assert.deepEqual(orient(d, { ...none, crop: { left: 20, top: 10, right: 40, bottom: 0 } }).toFinal({ x: 20, y: 10 }), { x: 0, y: 0 });
  // Clockwise: the top-left corner goes to the top-right.
  const o90 = orient(d, { ...none, rotate: 90 });
  assert.deepEqual(o90.final, { w: 100, h: 200 });
  assert.deepEqual(o90.toFinal({ x: 0, y: 0 }), { x: 100, y: 0 });
  assert.deepEqual(o90.toFinal({ x: 200, y: 100 }), { x: 0, y: 200 });
  // Counter-clockwise: the top-left corner goes to the bottom-left.
  assert.deepEqual(orient(d, { ...none, rotate: 270 }).toFinal({ x: 0, y: 0 }), { x: 0, y: 200 });
  assert.deepEqual(orient(d, { ...none, rotate: 180 }).toFinal({ x: 0, y: 0 }), { x: 200, y: 100 });
  assert.deepEqual(orient(d, { ...none, flipH: true }).toFinal({ x: 0, y: 30 }), { x: 200, y: 30 });
  assert.deepEqual(orient(d, { ...none, flipV: true }).toFinal({ x: 50, y: 0 }), { x: 50, y: 100 });
  // Flips come after the rotation.
  assert.deepEqual(orient(d, { ...none, rotate: 90, flipH: true }).toFinal({ x: 0, y: 0 }), { x: 0, y: 0 });
});
test("orient: goes back to the source exactly", () => {
  for (const rotate of [0, 90, 180, 270]) {
    for (const [flipH, flipV] of [[false, false], [true, false], [false, true], [true, true]]) {
      const o = orient(d, { crop: { left: 10, top: 6, right: 30, bottom: 4 }, rotate, flipH, flipV });
      const p = { x: 73, y: 41 };
      assert.deepEqual(o.toSource(o.toFinal(p)), p);
    }
  }
});

test("frameGeometry: is the aspect box in the source when nothing else is set", () => {
  const g = frameGeometry(hd, none, square, f(0, 0.5));
  assert.deepEqual(g.box, { x: 0, y: 0, w: 1080, h: 1080 });
  assert.deepEqual(g.boxFinal, g.box);
  assert.deepEqual(g.crop, { x: 0, y: 0, w: 1920, h: 1080 });
  assert.deepEqual(frameGeometry(hd, none, square, f(1, 0.5, 2)).box, { x: 1380, y: 270, w: 540, h: 540 });
});
test("frameGeometry: cuts the picture the manual crop leaves, and shows that region", () => {
  // 1920x1080 minus 100 left, 20 right, 80 top: 1800x1000 at (100, 80); 1:1 is 1000x1000.
  const s = { ...none, crop: { left: 100, top: 80, right: 20, bottom: 0 } };
  const g = frameGeometry(hd, s, square, f(0, 0));
  assert.deepEqual(g.crop, { x: 100, y: 80, w: 1800, h: 1000 });
  assert.deepEqual(g.box, { x: 100, y: 80, w: 1000, h: 1000 });
  assert.deepEqual(frameGeometry(hd, s, square, f(1, 1)).box, { x: 900, y: 80, w: 1000, h: 1000 });
});
test("frameGeometry: puts the box where it is in the source after rotation", () => {
  // Rotated 90 degrees clockwise: 1080x1920, a 1:1 box is 1080x1080. Its top is the source's left edge.
  const top = frameGeometry(hd, { ...none, rotate: 90 }, square, f(0.5, 0));
  assert.deepEqual(top.final, { w: 1080, h: 1920 });
  assert.deepEqual(top.boxFinal, { x: 0, y: 0, w: 1080, h: 1080 });
  assert.deepEqual(top.box, { x: 0, y: 0, w: 1080, h: 1080 });
  const bottom = frameGeometry(hd, { ...none, rotate: 90 }, square, f(0.5, 1));
  assert.deepEqual(bottom.box, { x: 840, y: 0, w: 1080, h: 1080 });
  // Counter-clockwise: the top of the rotated picture is the source's right edge.
  assert.deepEqual(frameGeometry(hd, { ...none, rotate: 270 }, square, f(0.5, 0)).box, { x: 840, y: 0, w: 1080, h: 1080 });
  assert.deepEqual(frameGeometry(hd, { ...none, rotate: 180 }, square, f(0, 0.5)).box, { x: 840, y: 0, w: 1080, h: 1080 });
});
test("frameGeometry: mirrors the box for flips", () => {
  assert.deepEqual(frameGeometry(hd, { ...none, flipH: true }, square, f(0, 0.5)).box, { x: 840, y: 0, w: 1080, h: 1080 });
  assert.deepEqual(frameGeometry(hd, { ...none, flipV: true }, { w: 16, h: 9 }, f(0.5, 0.5, 2)).box, { x: 480, y: 270, w: 960, h: 540 });
  assert.deepEqual(frameGeometry(hd, { ...none, flipV: true }, { w: 16, h: 9 }, f(0.5, 0, 2)).box, { x: 480, y: 540, w: 960, h: 540 });
});
test("frameGeometry: follows crop, then rotation", () => {
  const s = { crop: { left: 0, top: 0, right: 0, bottom: 480 }, rotate: 90, flipH: false, flipV: false };
  // 1920x600 turned is 600x1920; 1:1 is 600x600; at the bottom it is the source's right end.
  const g = frameGeometry(hd, s, square, f(0.5, 1));
  assert.deepEqual(g.final, { w: 600, h: 1920 });
  assert.deepEqual(g.box, { x: 1320, y: 0, w: 600, h: 600 });
});

test("dragging: moves the box with the pointer, in the picture's own directions", () => {
  const g = frameGeometry(hd, none, square, FRAME_DEFAULT);
  assert.deepEqual(moveFrame(g, FRAME_DEFAULT, { x: -420, y: 50 }), f(0, 0.5));
  assert.deepEqual(moveFrame(g, FRAME_DEFAULT, { x: 4000, y: 0 }), f(1, 0.5));
  assert.equal(moveFrame(g, FRAME_DEFAULT, { x: 210, y: 0 }).x, 0.75);
  const turned = frameGeometry(hd, { ...none, rotate: 90 }, square, f(0.5, 0));
  // Dragging right on the source is dragging down in the turned picture.
  assert.equal(moveFrame(turned, f(0.5, 0), { x: 420, y: 0 }).y, 0.5);
  assert.equal(moveFrame(turned, f(0.5, 0), { x: 420, y: 0 }).x, 0.5);
  const mirrored = frameGeometry(hd, { ...none, flipH: true }, square, f(0.5, 0.5));
  assert.equal(moveFrame(mirrored, f(0.5, 0.5), { x: 210, y: 0 }).x, 0.25);
});
test("dragging: zooms from a corner and keeps the opposite one", () => {
  const g = frameGeometry(hd, none, square, FRAME_DEFAULT);
  // Box is 420..1500 x 0..1080; pull the bottom-right corner in to 960 x 540.
  const z = resizeFrame(g, FRAME_DEFAULT, "br", { x: 960, y: 540 });
  assert.equal(z.zoom, 2);
  const b = frameGeometry(hd, none, square, z).box;
  assert.deepEqual([b.x, b.y, b.w, b.h], [420, 0, 540, 540]);
  // From the top-left corner the bottom-right stays.
  const tl = frameGeometry(hd, none, square, resizeFrame(g, FRAME_DEFAULT, "tl", { x: 960, y: 540 })).box;
  assert.deepEqual([tl.x + tl.w, tl.y + tl.h], [1500, 1080]);
  // Not past the picture, not past 8x.
  assert.equal(resizeFrame(g, FRAME_DEFAULT, "br", { x: 5000, y: 5000 }).zoom, 1);
  assert.equal(resizeFrame(g, FRAME_DEFAULT, "br", { x: 421, y: 1 }).zoom, 8);
});

test("keys: nudge and zoom stay in range", () => {
  assert.deepEqual(nudgeFrame(FRAME_DEFAULT, -1, 0), f(0, 0.5));
  assert.deepEqual(nudgeFrame(f(0.5, 0.5), 0.02, -0.02), f(0.52, 0.48));
  assert.equal(zoomFrame(FRAME_DEFAULT, -0.25).zoom, 1);
  assert.equal(zoomFrame(FRAME_DEFAULT, 0.25).zoom, 1.25);
  assert.equal(zoomFrame(f(0.5, 0.5, 7.9), 0.25).zoom, 8);
});
test("keys: sizes follow the probe's rotation", () => {
  assert.deepEqual(displaySize({ width: 1920, height: 1080, rotation: 90 }), { w: 1080, h: 1920 });
  assert.deepEqual(displaySize({ width: 1920, height: 1080, rotation: 0 }), hd);
});

test("describeFrame names a move, a zoom and a reset", () => {
  assert.equal(describeFrame(f(0.5, 0.5), f(0.6, 0.5)).kind, "move");
  assert.equal(describeFrame(f(0.5, 0.5), f(0.5, 0.5, 2)).kind, "zoom");
  assert.equal(describeFrame(f(0.2, 0.5, 2), FRAME_DEFAULT).kind, "reset");
});

test("snapFrame: snaps an axis to the centre within reach and not outside it", () => {
  const near = f(0.51, 0.5); // box 8 px off the centre
  assert.deepEqual(snapFrame(frameGeometry(hd, none, square, near), near, 8), { frame: f(0.5, 0.5), x: true, y: false });
  const far = f(0.52, 0.5); // 17 px off
  assert.deepEqual(snapFrame(frameGeometry(hd, none, square, far), far, 8), { frame: far, x: false, y: false });
});

test("snapFrame: each axis on its own", () => {
  const p = { w: 1000, h: 1000 };
  const tall = { w: 9, h: 16 };
  const at = (x: number, y: number) => ({ x, y, zoom: 2 });
  const snap = (fr: ReturnType<typeof at>, reach: number) => snapFrame(frameGeometry(p, none, tall, fr), fr, reach);
  const both = snap(at(0.46, 0.53), 100);
  assert.deepEqual([both.x, both.y], [true, true]);
  const onlyY = snap(at(0.2, 0.52), 30);
  assert.deepEqual([onlyY.x, onlyY.y, onlyY.frame.x, onlyY.frame.y], [false, true, 0.2, 0.5]);
});

test("snapFrame: an axis with no room cannot snap", () => {
  const g = frameGeometry(hd, none, square, f(0.3, 0.3));
  const s = snapFrame(g, f(0.3, 0.3), 5000);
  assert.deepEqual([s.x, s.y, s.frame.y], [true, false, 0.3]);
});

test("snapFrame: at zoom 1 the one free axis snaps to the exact centre", () => {
  const fr = f(0.51, 0.5);
  const s = snapFrame(frameGeometry(hd, none, square, fr), fr, 20);
  assert.deepEqual([s.x, s.y, isCentred(s.frame)], [true, false, true]);
});

test("guideLines: centre lines of the picture, on the source axis the rotation gives", () => {
  const g = frameGeometry(hd, none, square, FRAME_DEFAULT);
  assert.deepEqual(guideLines(g, { x: true, y: false }), [{ x: 960, y: 0, w: 0, h: 1080 }]);
  assert.deepEqual(guideLines(g, { x: false, y: true }), [{ x: 0, y: 540, w: 1920, h: 0 }]);
  const turned = frameGeometry(hd, { ...none, rotate: 90 }, square, FRAME_DEFAULT);
  // A vertical line in the turned picture is horizontal in the source.
  assert.deepEqual(guideLines(turned, { x: true, y: false }), [{ x: 0, y: 540, w: 1920, h: 0 }]);
  assert.deepEqual(guideLines(g, { x: false, y: false }), []);
});
