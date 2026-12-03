import assert from "node:assert/strict";
import { test } from "node:test";
import type { ExportProgress, ExportSettings, JobState, QueueJob, Summary } from "./api.ts";
import { DEFAULT_SETTINGS, LOSSLESS } from "./export-prefs.ts";
import { badge, canMove, canRetry, focusAfterLeave, goalLabel, jobSummary, overall, queuedLabel, runningJob, stepFocus, unfinished, waiting } from "./queue.ts";
import { clearFinishedWhy, moveWhy, noFilesWhy, retryWhy } from "./reasons.ts";

const job = (id: string, state: JobState, over: Partial<QueueJob> = {}): QueueJob => ({ id, name: `${id}.mp4`, summary: "", items: 1, state, copied: false, ...over });
const progress = (percent: number, item = 1, items = 1): ExportProgress => ({ percent, speed: null, eta: null, stage: "Encoding", item, items });
const jobs = [job("a", "done"), job("b", "running"), job("c", "waiting"), job("d", "waiting"), job("e", "failed")];

test("counts: unfinished, waiting, running", () => {
  assert.equal(unfinished(jobs), 3);
  assert.equal(waiting(jobs), 2);
  assert.equal(runningJob(jobs)?.id, "b");
  assert.equal(runningJob([job("a", "done")]), null);
});

test("overall progress counts finished files of a job", () => {
  assert.equal(overall(progress(0.5)), 0.5);
  assert.equal(overall(progress(0.5, 2, 4)), 0.375);
});

test("the sidebar badge: count, and the percent while one runs", () => {
  assert.equal(badge([job("a", "done")], null), null);
  assert.equal(badge(jobs, null), "3");
  assert.equal(badge(jobs, progress(0.426)), "3 · 42%");
  assert.equal(badge([job("a", "waiting")], progress(0.5)), "1", "stale progress without a running job");
  assert.equal(queuedLabel(3), "+3 queued");
});

test("arrow keys step through rows and stop at the ends", () => {
  assert.equal(stepFocus(jobs, null, 1), "a");
  assert.equal(stepFocus(jobs, null, -1), "e");
  assert.equal(stepFocus(jobs, "a", -1), "a");
  assert.equal(stepFocus(jobs, "c", 1), "d");
  assert.equal(stepFocus(jobs, "e", 1), "e");
  assert.equal(stepFocus([], null, 1), null);
});

test("focus after a row leaves goes to the row that takes its place", () => {
  assert.equal(focusAfterLeave(jobs, "c"), "d");
  assert.equal(focusAfterLeave(jobs, "e"), "d");
  assert.equal(focusAfterLeave([job("a", "done")], "a"), null);
});

test("only waiting jobs move, and only past another waiting one", () => {
  assert.equal(canMove(jobs, "c", -1), false);
  assert.equal(canMove(jobs, "c", 1), true);
  assert.equal(canMove(jobs, "d", 1), false);
  assert.equal(canMove(jobs, "b", 1), false);
  assert.equal(moveWhy(jobs, "b", 1), "Only waiting jobs move");
  assert.equal(moveWhy(jobs, "c", -1), "Already first");
  assert.equal(moveWhy(jobs, "d", 1), "Already last");
  assert.equal(moveWhy(jobs, "c", 1), null);
});

test("retry applies to failed and cancelled jobs", () => {
  assert.equal(canRetry(job("a", "failed")), true);
  assert.equal(canRetry(job("a", "cancelled")), true);
  assert.equal(retryWhy(job("a", "done")), "Only failed or cancelled jobs retry");
  assert.equal(retryWhy(job("a", "failed")), null);
});

test("clearing needs a finished job; files need outcomes", () => {
  assert.equal(clearFinishedWhy([job("a", "waiting")]), "No finished jobs");
  assert.equal(clearFinishedWhy(jobs), null);
  assert.equal(noFilesWhy(job("a", "done")), "No files made");
  const out = { output: "/x/a.mp4", size: 1, length: 1, encoder: "", retries: 0, note: null };
  assert.equal(noFilesWhy(job("a", "done", { outcomes: [out] })), null);
});

const settings = (over: Partial<ExportSettings>): ExportSettings => ({ ...DEFAULT_SETTINGS, ...over });
const plan = (over: Partial<Summary> = {}): Summary => ({ action: "", encoder: "CPU", width: 1080, height: 462, fps: 30, videoKbps: null, audioKbps: null, length: 10, estimatedBytes: null, estimateExact: false, copyFits: false, copyBytes: null, ...over });

test("goal labels follow the export bar", () => {
  assert.equal(goalLabel(settings({ goal: { kind: "size", mb: 10 } })), "Under 10 MB");
  assert.equal(goalLabel(settings({ goal: { kind: "quality", level: "high" } })), "High quality");
  assert.equal(goalLabel(settings({ goal: { kind: "copy" } })), "Original quality");
  assert.equal(goalLabel(settings({ goal: { kind: "bitrate", kbps: 800 } })), "800 kbps");
  assert.equal(goalLabel(settings(LOSSLESS)), "Visually lossless");
});

test("a job summary is size, frame rate and goal", () => {
  const s = settings({ goal: { kind: "size", mb: 10 } });
  assert.equal(jobSummary(plan(), s), "1080×462 · 30 fps · Under 10 MB");
  assert.equal(jobSummary(null, { ...s, resolution: "720", fps: "auto" }, 3), "3 files · 720p · Under 10 MB");
  assert.equal(jobSummary(plan(), settings({ goal: { kind: "copy" } })), "Original quality");
});
