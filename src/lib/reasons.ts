import type { Format, PlanPreview, QueueJob } from "./api.ts";
import { isAudioFormat, NOT_IN_BUILD } from "./export-prefs.ts";
import { canMove, canRetry, isFinished, outputs } from "./queue.ts";

/**
 * Why a control is greyed out: one place that maps state to a few words of fact.
 * Every function returns the reason, or null when the control is usable.
 */

export const COPY_WHY = "Not available with Original quality";
export const NO_VIDEO = "No video open";
export const NO_ASPECT = "No aspect ratio set";
export const AUDIO_ONLY = "Not available for audio-only formats";
export const WHEN_JOINING = "Not available when joining clips";

/** Picture controls (resolution, aspect, fps, effects on the picture): stream copy and audio-only formats have none. */
export function pictureWhy(copy: boolean, format: Format): string | null {
  return copy ? COPY_WHY : isAudioFormat(format) ? AUDIO_ONLY : null;
}

/** The format picker itself. */
export const formatWhy = (copy: boolean): string | null => (copy ? COPY_WHY : null);

/** One format in the picker. */
export function formatItemWhy(f: Format, unavailable: string | null | undefined, joined: boolean): string | null {
  return unavailable ? NOT_IN_BUILD : joined && f === "gif" ? WHEN_JOINING : null;
}

/** A fixed resolution (`"720"`) taller than the picture's short side. */
export const resolutionItemWhy = (r: string, srcShort: number): string | null => (srcShort > 0 && Number(r) > srcShort ? `Higher than the source (${srcShort}p)` : null);

/** A fixed frame rate above the source's. */
export const fpsItemWhy = (f: string, srcFps: number): string | null => (srcFps > 0 && Number(f) > srcFps ? `Higher than the source (${srcFps} fps)` : null);

/** The audio tracks menu. */
export function tracksWhy(count: number, gif: boolean): string | null {
  return gif ? "GIF has no sound" : count === 0 ? "No audio in this file" : null;
}

/** Keeping tracks apart: audio-only files come out as a single track. */
export const separateWhy = (format: Format): string | null => (format === "mp3" ? "MP3 can only hold one track" : format === "m4a" ? "M4A can only hold one track" : null);

/** Why several tracks come out as one although "separate" is chosen: MP3 always, otherwise when the plan says one track; null when they stay apart or it cannot be told. */
export function mixedAnyway(mode: "mix" | "separate", ticked: number, format: Format, s: PlanPreview["summary"] | undefined): string | null {
  if (mode !== "separate" || ticked < 2) return null;
  return separateWhy(format) ?? (s?.audioTracks === 1 ? "Mixed into one track" : null);
}

/** The Export button. */
export function exportWhy(o: { media: boolean; ready: boolean; planning: boolean; error: string | null }): string | null {
  if (!o.media) return NO_VIDEO;
  if (!o.ready) return "ffmpeg isn't ready";
  if (o.error) return o.error;
  return o.planning ? "Still working out the plan" : null;
}

/** The video encoder and what only it has (speed, passes, rotate, flip, crop): none for stream copy, audio formats and GIF. */
export function videoCodecWhy(copy: boolean, format: Format): string | null {
  return copy ? COPY_WHY : isAudioFormat(format) ? AUDIO_ONLY : format === "gif" ? "Not available for GIF" : null;
}

/** The audio settings of the dialog. `ticked` is how many tracks are ticked. */
export function audioReasons(o: { gif: boolean; sourceTracks: number; ticked: number; copy: boolean; format: Format; audioCodec: string }) {
  const none = o.gif ? "GIF has no sound" : o.sourceTracks === 0 ? "No audio in this file" : o.ticked === 0 ? "No audio track selected" : null;
  const copyCodec = o.audioCodec === "copy" ? "Not available with the Copy codec" : null;
  return {
    codec: none ?? (o.copy ? COPY_WHY : isAudioFormat(o.format) ? "Fixed by the format" : null),
    bitrate: none ?? (o.copy ? COPY_WHY : copyCodec),
    filters: none ?? copyCodec,
  };
}

/** The crop frame: a shape to cut to, the Crop fill, and a picture to cut. */
export function frameWhy(o: { copy: boolean; format: Format; aspect: string | null; fill: "crop" | "blur" }): string | null {
  return pictureWhy(o.copy, o.format) ?? (o.aspect == null ? NO_ASPECT : o.fill === "blur" ? "Not available with Blur fill" : null);
}

/** Moving a queued job: only waiting jobs move, and only past another waiting one. */
export function moveWhy(jobs: QueueJob[], id: string, dir: -1 | 1): string | null {
  const job = jobs.find((j) => j.id === id);
  if (!job || job.state !== "waiting") return "Only waiting jobs move";
  return canMove(jobs, id, dir) ? null : dir < 0 ? "Already first" : "Already last";
}

/** Retrying a queued job. */
export const retryWhy = (job: QueueJob): string | null => (canRetry(job) ? null : "Only failed or cancelled jobs retry");

/** Clearing the finished jobs from the queue. */
export const clearFinishedWhy = (jobs: QueueJob[]): string | null => (jobs.some(isFinished) ? null : "No finished jobs");

/** Copying, showing or opening what a job made. */
export const noFilesWhy = (job: QueueJob): string | null => (outputs(job).length > 0 ? null : "No files made");

/** Adding clips to the export queue needs ffmpeg. */
export const queueWhy = (ready: boolean): string | null => (ready ? null : "ffmpeg isn't ready");

/** Adding clips to the reel: none left to add when each is in it already. */
export const reelAddWhy = (inReel: number, total: number): string | null => (total > 0 && inReel === total ? (total === 1 ? "Already in the reel" : "All already in the reel") : null);

/** Moving clips into a folder they are all in already. */
export const MOVE_HERE = "Already in this folder";
