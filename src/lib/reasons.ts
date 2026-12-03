import type { Format, PlanPreview } from "./api.ts";
import { isAudioFormat, NOT_IN_BUILD } from "./export-prefs.ts";

/**
 * Why a control is greyed out: one place that maps state to a few words of fact.
 * Every function returns the reason, or null when the control is usable.
 */

export const COPY_WHY = "Original quality keeps the source as is";
export const NO_VIDEO = "No video open";
export const NO_ASPECT = "No aspect ratio set";

/** Picture controls (resolution, aspect, fps, effects on the picture): stream copy and audio-only formats have none. */
export function pictureWhy(copy: boolean, format: Format): string | null {
  return copy ? COPY_WHY : isAudioFormat(format) ? "Audio only" : null;
}

/** The format picker itself. */
export const formatWhy = (copy: boolean): string | null => (copy ? COPY_WHY : null);

/** One format in the picker. */
export function formatItemWhy(f: Format, unavailable: string | null | undefined, joined: boolean): string | null {
  return unavailable ? NOT_IN_BUILD : joined && f === "gif" ? "Not when joining" : null;
}

/** A fixed resolution (`"720"`) taller than the picture's short side. */
export const resolutionItemWhy = (r: string, srcShort: number): string | null => (srcShort > 0 && Number(r) > srcShort ? `Above source (${srcShort}p)` : null);

/** A fixed frame rate above the source's. */
export const fpsItemWhy = (f: string, srcFps: number): string | null => (srcFps > 0 && Number(f) > srcFps ? `Source is ${srcFps} fps` : null);

/** The audio tracks menu. */
export function tracksWhy(count: number, gif: boolean): string | null {
  return gif ? "GIF has no sound" : count === 0 ? "No audio in this file" : null;
}

/** Keeping tracks apart: audio-only files come out as a single track. */
export const separateWhy = (format: Format): string | null => (format === "mp3" ? "MP3 holds one track" : format === "m4a" ? "M4A is exported as one track" : null);

/** Why several tracks come out as one although "separate" is chosen: MP3 always, otherwise when the plan says one track; null when they stay apart or it cannot be told. */
export function mixedAnyway(mode: "mix" | "separate", ticked: number, format: Format, s: PlanPreview["summary"] | undefined): string | null {
  if (mode !== "separate" || ticked < 2) return null;
  return separateWhy(format) ?? (s?.audioTracks === 1 ? "Mixed into one track" : null);
}

/** The Export button. */
export function exportWhy(o: { media: boolean; ready: boolean; running: boolean; planning: boolean; error: string | null }): string | null {
  if (!o.media) return NO_VIDEO;
  if (!o.ready) return "ffmpeg is not ready";
  if (o.running) return "Export running";
  if (o.error) return o.error;
  return o.planning ? "Working out the plan" : null;
}

/** The video encoder and what only it has (speed, passes, rotate, flip, crop): none for stream copy, audio formats and GIF. */
export function videoCodecWhy(copy: boolean, format: Format): string | null {
  return copy ? COPY_WHY : isAudioFormat(format) ? "Audio only" : format === "gif" ? "Not for GIF" : null;
}

/** The audio settings of the dialog. `ticked` is how many tracks are ticked. */
export function audioReasons(o: { gif: boolean; sourceTracks: number; ticked: number; copy: boolean; format: Format; audioCodec: string }) {
  const none = o.gif ? "GIF has no sound" : o.sourceTracks === 0 ? "No audio in this file" : o.ticked === 0 ? "No tracks ticked" : null;
  const copyCodec = o.audioCodec === "copy" ? "Not with Copy" : null;
  return {
    codec: none ?? (o.copy ? COPY_WHY : isAudioFormat(o.format) ? "Set by the format" : null),
    bitrate: none ?? (o.copy ? COPY_WHY : copyCodec),
    filters: none ?? copyCodec,
  };
}

/** The crop frame: a shape to cut to, the Crop fill, and a picture to cut. */
export function frameWhy(o: { copy: boolean; format: Format; aspect: string | null; fill: "crop" | "blur" }): string | null {
  return pictureWhy(o.copy, o.format) ?? (o.aspect == null ? NO_ASPECT : o.fill === "blur" ? "Blur keeps the whole picture" : null);
}
