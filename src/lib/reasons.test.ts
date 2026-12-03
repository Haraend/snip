import assert from "node:assert/strict";
import { test } from "node:test";
import { AUDIO_ONLY, COPY_WHY, WHEN_JOINING, exportWhy, formatItemWhy, fpsItemWhy, mixedAnyway, pictureWhy, resolutionItemWhy, separateWhy, tracksWhy } from "./reasons.ts";

type Sum = Parameters<typeof mixedAnyway>[3];

test("picture controls say why they are off", () => {
  assert.equal(pictureWhy(true, "mp4-h264"), COPY_WHY);
  assert.equal(pictureWhy(false, "mp3"), AUDIO_ONLY);
  assert.equal(pictureWhy(false, "m4a"), AUDIO_ONLY);
  assert.equal(pictureWhy(false, "gif"), null);
});

test("picker items say why they are off", () => {
  assert.equal(formatItemWhy("gif", null, true), WHEN_JOINING);
  assert.equal(formatItemWhy("gif", null, false), null);
  assert.equal(formatItemWhy("mp4-av1", "no encoder", false), "Your ffmpeg build doesn't support this");
  assert.equal(resolutionItemWhy("1440", 1080), "Higher than the source (1080p)");
  assert.equal(resolutionItemWhy("720", 1080), null);
  assert.equal(resolutionItemWhy("1440", 0), null);
  assert.equal(fpsItemWhy("60", 30), "Higher than the source (30 fps)");
  assert.equal(fpsItemWhy("24", 30), null);
});

test("tracks", () => {
  assert.equal(tracksWhy(2, true), "GIF has no sound");
  assert.equal(tracksWhy(0, false), "No audio in this file");
  assert.equal(tracksWhy(2, false), null);
  assert.equal(separateWhy("mp3"), "MP3 can only hold one track");
  assert.equal(separateWhy("m4a"), "M4A can only hold one track");
  assert.equal(separateWhy("mp4-h264"), null);
});

test("separate that comes out mixed is explained", () => {
  const one = { audioTracks: 1 } as Sum;
  assert.equal(mixedAnyway("separate", 2, "mp3", one), "MP3 can only hold one track");
  assert.equal(mixedAnyway("separate", 2, "mp4-h264", one), "Mixed into one track");
  assert.equal(mixedAnyway("separate", 2, "mp4-h264", { audioTracks: 2 } as Sum), null);
  assert.equal(mixedAnyway("separate", 2, "mp4-h264", {} as Sum), null, "unknown stays quiet");
  assert.equal(mixedAnyway("separate", 2, "mp3", undefined), "MP3 can only hold one track", "MP3 is known without a plan");
  assert.equal(mixedAnyway("mix", 2, "mp3", one), null);
  assert.equal(mixedAnyway("separate", 1, "mp3", one), null);
});

test("the export button", () => {
  const ok = { media: true, ready: true, running: false, planning: false, error: null };
  assert.equal(exportWhy(ok), null);
  assert.equal(exportWhy({ ...ok, media: false }), "No video open");
  assert.equal(exportWhy({ ...ok, running: true }), "An export is running");
  assert.equal(exportWhy({ ...ok, error: "Too short" }), "Too short");
  assert.equal(exportWhy({ ...ok, planning: true }), "Still working out the plan");
});

test("video-only and audio-only dialog controls", async () => {
  const { videoCodecWhy, audioReasons } = await import("./reasons.ts");
  assert.equal(videoCodecWhy(true, "mp4-h264"), COPY_WHY);
  assert.equal(videoCodecWhy(false, "m4a"), AUDIO_ONLY);
  assert.equal(videoCodecWhy(false, "gif"), "Not available for GIF");
  assert.equal(videoCodecWhy(false, "webm-vp9"), null);
  const base = { gif: false, sourceTracks: 2, ticked: 2, copy: false, format: "mp4-h264" as const, audioCodec: "auto" };
  assert.deepEqual(audioReasons(base), { codec: null, bitrate: null, filters: null });
  assert.equal(audioReasons({ ...base, gif: true }).codec, "GIF has no sound");
  assert.equal(audioReasons({ ...base, sourceTracks: 0 }).filters, "No audio in this file");
  assert.equal(audioReasons({ ...base, ticked: 0 }).bitrate, "No audio track selected");
  assert.equal(audioReasons({ ...base, copy: true }).codec, COPY_WHY);
  assert.equal(audioReasons({ ...base, copy: true }).filters, null);
  assert.equal(audioReasons({ ...base, format: "mp3" }).codec, "Fixed by the format");
  assert.deepEqual(audioReasons({ ...base, audioCodec: "copy" }), { codec: null, bitrate: "Not available with the Copy codec", filters: "Not available with the Copy codec" });
});
