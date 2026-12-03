import type { AudioMode, AudioTrack, Container, Effects, ExportOptions, ExportPrefs, ExportSettings, Format, Goal, FilesOptions, PlanPreview, Probe, SavedPreset, ToolsStatus, Transition, TransitionStyle } from "./api.ts";
import { clampFrame, cropBox, FRAME_DEFAULT } from "./frame.ts";
import { speedOf, type Segment, volumeOf } from "./segments.ts";
import { formatBitrate, formatMB } from "./time.ts";

export const DEFAULT_SETTINGS: ExportSettings = {
  goal: { kind: "size", mb: 10 },
  resolution: "auto",
  fps: "auto",
  format: "mp4-h264",
  speed: "balanced",
  encoder: "auto",
  passes: 2,
  width: null,
  height: null,
  rotate: 0,
  flipH: false,
  flipV: false,
  crop: null,
  audioCodec: "auto",
  audioKbps: null,
  channels: "auto",
  gainDb: 0,
  normalize: false,
  container: null,
  audioMode: "mix",
  effects: { fadeIn: 0, fadeOut: 0, bars: false, pop: false, sharpen: false, aspect: null, fill: "crop", frame: FRAME_DEFAULT },
};

export const DEFAULT_TRANSITION: Transition = { style: "cut", seconds: 0.5, scope: "videos" };

export const DEFAULT_PREFS: ExportPrefs = { ...DEFAULT_SETTINGS, presets: [], transition: DEFAULT_TRANSITION };

/** Effects from any earlier version: an old `vertical: "crop" | "blur"` becomes a 9:16 aspect with that fill. */
function migrateEffects(raw: unknown): Effects {
  const { vertical, ...rest } = (raw ?? {}) as Record<string, unknown>;
  const e = { ...DEFAULT_SETTINGS.effects, ...rest } as Effects;
  e.frame = clampFrame(e.frame);
  if ((vertical === "crop" || vertical === "blur") && rest.aspect === undefined) {
    e.aspect = "9:16";
    e.fill = vertical;
  }
  return e;
}

/** Saved prefs (or a preset) from any earlier version, with every field present. Old crossfade on -> crossfade, off -> cut. */
export function migratePrefs(saved: Partial<ExportPrefs> | null | undefined, base: ExportPrefs = DEFAULT_PREFS): ExportPrefs {
  const p = { ...base, ...(saved ?? {}) } as ExportPrefs;
  p.effects = migrateEffects(saved?.effects);
  p.presets = (p.presets ?? []).map((x) => ({ ...x, settings: { ...DEFAULT_SETTINGS, ...x.settings, effects: migrateEffects(x.settings.effects) } }));
  if (saved?.transition) p.transition = { ...DEFAULT_TRANSITION, ...saved.transition };
  else if (saved?.reelFade) p.transition = { style: saved.reelFade.on ? "crossfade" : "cut", seconds: saved.reelFade.seconds > 0 ? saved.reelFade.seconds : 0.5, scope: "all" };
  else p.transition = base.transition;
  delete p.reelFade;
  return p;
}

export const TRANSITIONS: { value: TransitionStyle; label: string }[] = [
  { value: "cut", label: "Cut" },
  { value: "crossfade", label: "Crossfade" },
  { value: "black", label: "Dip to black" },
  { value: "flash", label: "Flash" },
  { value: "whip", label: "Whip" },
  { value: "zoom", label: "Zoom" },
  { value: "glitch", label: "Glitch" },
];

/** The next (1) or previous (-1) style, wrapping, skipping the ones this build cannot make. */
export function cycleStyle(current: TransitionStyle, dir: 1 | -1, unavailable: string[] = []): TransitionStyle {
  const all = TRANSITIONS.map((t) => t.value);
  const at = all.indexOf(current);
  for (let n = 1; n <= all.length; n++) {
    const next = all[(((at + dir * n) % all.length) + all.length) % all.length];
    if (next === "cut" || !unavailable.includes(next)) return next;
  }
  return current;
}

export const styleLabel = (v: TransitionStyle): string => TRANSITIONS.find((t) => t.value === v)?.label ?? v;

// ---------- what an export sends ----------

interface Caps {
  /** Goal is stream copy: nothing can be applied. */
  copy: boolean;
  tools: Pick<ToolsStatus, "unavailableTransitions" | "unavailableEffects"> | null;
}

/** The effects that will really be applied: none for stream copy, none this build cannot make. */
export function effectiveEffects(e: Effects, { copy, tools }: Caps): Effects {
  if (copy) return { ...DEFAULT_SETTINGS.effects };
  const no = tools?.unavailableEffects ?? [];
  return {
    fadeIn: no.includes("fadeIn") ? 0 : Math.max(0, e.fadeIn),
    fadeOut: no.includes("fadeOut") ? 0 : Math.max(0, e.fadeOut),
    bars: e.bars && !no.includes("bars"),
    pop: e.pop && !no.includes("pop"),
    sharpen: e.sharpen && !no.includes("sharpen"),
    aspect: no.includes("aspect") ? null : validAspect(e.aspect),
    fill: e.fill,
    frame: clampFrame(e.frame),
  };
}

// ---------- aspect ratio ----------

export const ASPECTS = ["16:9", "21:9", "4:3", "1:1", "4:5", "9:16"];

/** "W:H" as numbers, or null when it is not positive numbers within 4:1 to 1:4. */
export function parseAspect(a: string | null | undefined): { w: number; h: number } | null {
  const m = /^\s*(\d+(?:\.\d+)?)\s*:\s*(\d+(?:\.\d+)?)\s*$/.exec(a ?? "");
  if (!m) return null;
  const w = Number(m[1]);
  const h = Number(m[2]);
  const r = w / h;
  return w > 0 && h > 0 && r >= 0.25 - 1e-9 && r <= 4 + 1e-9 ? { w, h } : null;
}

/** The aspect if it is usable, else null (source shape). */
export const validAspect = (a: string | null | undefined): string | null => (parseAspect(a) ? (a as string).replace(/\s+/g, "") : null);

/** The effects with a new shape: the frame keeps its position and goes back to zoom 1. */
export const withAspect = (e: Effects, aspect: string | null): Effects => ({ ...e, aspect, frame: { ...clampFrame(e.frame), zoom: 1 } });

/** The next (1) or previous (-1) preset shape, wrapping through the source shape; a custom shape steps to the first or last. */
export function cycleAspect(current: string | null, dir: 1 | -1): string | null {
  const all: (string | null)[] = [null, ...ASPECTS];
  const at = all.indexOf(current);
  if (at < 0) return dir === 1 ? all[0] : all[all.length - 1];
  return all[(at + dir + all.length) % all.length];
}

const evenDown = (n: number) => Math.max(2, Math.floor(n / 2 + 1e-6) * 2);

/** The frame after the aspect step. Crop: the largest even box of that shape inside the picture, divided by the zoom. Blur: the short side stays, the long side is capped at the source's long side. */
export function aspectFrame(f: { w: number; h: number }, aspect: string | null, fill: Effects["fill"], zoom = 1): { w: number; h: number } {
  const a = parseAspect(aspect);
  if (!a) return f;
  const r = a.w / a.h;
  if (fill === "crop") {
    const { w, h } = cropBox({ w: evenDown(f.w), h: evenDown(f.h) }, a, { ...FRAME_DEFAULT, zoom });
    return { w, h };
  }
  const short = Math.min(f.w, f.h);
  const long = Math.max(f.w, f.h);
  let w = r >= 1 ? short * r : short;
  let h = r >= 1 ? short : short / r;
  const over = Math.max(w, h);
  if (over > long) {
    w = (w * long) / over;
    h = (h * long) / over;
  }
  return { w: evenDown(w), h: evenDown(h) };
}

/** Whether the picture is cut to the aspect shape by a movable frame: a shape is set, the fill is crop, and the export has a picture to cut. */
export const frameApplies = (e: Effects, { copy, tools }: Caps, format: Format): boolean => !isAudioFormat(format) && effectiveEffects(e, { copy, tools }).aspect != null && e.fill === "crop";

/** How many effects of the Effects tab are on. The aspect ratio is a picture setting (Video tab, next to crop) and does not count. */
export const effectCount = (e: Effects): number => (e.fadeIn > 0 ? 1 : 0) + (e.fadeOut > 0 ? 1 : 0) + (e.bars ? 1 : 0) + (e.pop ? 1 : 0) + (e.sharpen ? 1 : 0);

/** The transition to send, or undefined for a plain cut (also for stream copy and styles this build cannot make). */
export function effectiveTransition(t: Transition, { copy, tools }: Caps, scope: Transition["scope"] = t.scope): Transition | undefined {
  if (copy || t.style === "cut" || (tools?.unavailableTransitions ?? []).includes(t.style) || !(t.seconds > 0)) return undefined;
  return { style: t.style, seconds: t.seconds, scope };
}

type Base = Pick<ExportOptions, "start" | "end" | "audio" | "gpu">;

/**
 * The options of each export path. `single`: the open video's active segment, with its speed and volume.
 * `separate`: one file per segment; the ranges carry speed and volume. `join`: the open video's segments in
 * one file (transition between every two). `reel`: pieces of several videos (transition scope as set).
 */
export function exportOptions(path: "single" | "separate" | "join" | "reel", prefs: ExportPrefs, caps: Caps, base: Base, seg?: Segment): ExportOptions {
  const o: ExportOptions = { ...settingsOf(prefs), ...base, effects: effectiveEffects(prefs.effects, caps) };
  if (path === "single" && seg) {
    o.playbackSpeed = speedOf(seg);
    o.volume = volumeOf(seg);
  } else if (path === "join" || path === "reel") {
    const t = effectiveTransition(prefs.transition, caps, path === "join" ? "all" : undefined);
    if (t) o.transition = t;
  }
  return o;
}

/** Options for whole-file exports: every file as it is, at normal speed and volume, with the effects. */
export function filesOptions(prefs: ExportSettings, caps: Caps, gpu: boolean): FilesOptions {
  return { ...settingsOf(prefs), effects: effectiveEffects(prefs.effects, caps), gpu, playbackSpeed: 1, volume: 1 };
}

const KEYS = Object.keys(DEFAULT_SETTINGS) as (keyof ExportSettings)[];

/** The export settings out of the saved prefs (drops the preset list and anything stale). */
export function settingsOf(p: ExportSettings): ExportSettings {
  const out: Record<string, unknown> = {};
  for (const k of KEYS) out[k] = p[k];
  const e = { ...DEFAULT_SETTINGS.effects, ...p.effects };
  out.effects = { fadeIn: e.fadeIn, fadeOut: e.fadeOut, bars: e.bars, pop: e.pop, sharpen: e.sharpen, aspect: e.aspect, fill: e.fill, frame: clampFrame(e.frame) };
  return out as unknown as ExportSettings;
}

export function sameSettings(a: ExportSettings, b: ExportSettings): boolean {
  return JSON.stringify(settingsOf(a)) === JSON.stringify(settingsOf(b));
}

/** Constant quality at CRF 16, resolution and frame rate left as the source has them. */
export const LOSSLESS: Pick<ExportSettings, "resolution" | "fps"> & { goal: Goal } = { goal: { kind: "crf", value: 16 }, resolution: "source", fps: "source" };

/** Whether the settings are the Visually lossless choice. */
export const isLossless = (s: Pick<ExportSettings, "goal" | "resolution" | "fps" | "width" | "height">): boolean =>
  s.goal.kind === "crf" && s.goal.value === 16 && s.resolution === LOSSLESS.resolution && s.fps === LOSSLESS.fps && s.width == null && s.height == null;

export const BUILTIN_PRESETS: SavedPreset[] = [
  ...[8, 10, 20, 50, 500].map((mb) => ({ name: `Under ${mb} MB`, settings: { ...DEFAULT_SETTINGS, goal: { kind: "size", mb } } as ExportSettings })),
  { name: "Visually lossless", settings: { ...DEFAULT_SETTINGS, ...LOSSLESS } },
];

export const FORMATS: { value: Format; label: string; codec: "h264" | "h265" | "av1" | "vp9" | null }[] = [
  { value: "mp4-h264", label: "MP4 · H.264", codec: "h264" },
  { value: "mp4-h265", label: "MP4 · H.265", codec: "h265" },
  { value: "mp4-av1", label: "MP4 · AV1", codec: "av1" },
  { value: "webm-vp9", label: "WebM · VP9", codec: "vp9" },
  { value: "gif", label: "GIF", codec: null },
  { value: "mp3", label: "MP3", codec: null },
  { value: "m4a", label: "M4A", codec: null },
];

export const NOT_IN_BUILD = "Your ffmpeg build doesn't support this";

/** Containers a format can go in, the format's own first. Mirrors `containers_for` in plan.rs. */
export function containersFor(f: Format): Container[] {
  switch (f) {
    case "mp4-h264":
    case "mp4-h265":
      return ["mp4", "mkv", "mov"];
    case "mp4-av1":
      return ["mp4", "mkv", "webm"];
    case "webm-vp9":
      return ["webm", "mkv", "mp4"];
    default:
      return [];
  }
}

export const CONTAINER_LABEL: Record<Container, string> = { mp4: "MP4", mkv: "MKV", webm: "WebM", mov: "MOV" };

/** Which audio encoders a container takes. Mirrors `audio_out` in plan.rs. */
export function containerTakes(c: Container, codec: "aac" | "opus" | "mp3"): boolean {
  if (codec === "opus") return c !== "mov";
  return c !== "webm";
}

export const isAudioFormat = (f: Format) => f === "mp3" || f === "m4a";

const CODEC_NAMES: Record<string, string> = { aac: "AAC", opus: "Opus", mp3: "MP3", ac3: "AC-3", eac3: "E-AC-3", flac: "FLAC", vorbis: "Vorbis", alac: "ALAC", dts: "DTS" };

export function audioCodecName(codec: string): string {
  if (codec.startsWith("pcm_")) return "PCM";
  return CODEC_NAMES[codec] ?? codec.toUpperCase();
}

export function channelName(n: number): string {
  return { 1: "mono", 2: "stereo", 6: "5.1", 8: "7.1" }[n] ?? `${n} ch`;
}

export function trackLabel(t: AudioTrack, i: number): string {
  return [`Track ${i + 1}`, audioCodecName(t.codec), channelName(t.channels), t.title].filter(Boolean).join(" · ");
}

/** Compact state of the track menu: All tracks, Tracks 1+3, Track 2, No audio; with a mode, several tracks add · mixed or · separate (`short` drops the word Tracks). */
export function trackSummary(count: number, ticked: number[], mode?: AudioMode, short = false): string {
  const sel = [...new Set(ticked)].filter((i) => i < count).sort((a, b) => a - b);
  if (count === 0 || sel.length === 0) return "No audio";
  if (sel.length === 1) return count === 1 ? "Track 1" : `Track ${sel[0] + 1}`;
  const nums = sel.map((i) => i + 1).join("+");
  const what = sel.length === count ? (short ? "All" : "All tracks") : short ? nums : `Tracks ${nums}`;
  return mode ? `${what} · ${mode === "mix" ? "mixed" : "separate"}` : what;
}

/** How many tracks are really ticked (ticks past the file's tracks do not count). */
export const tickedCount = (count: number, ticked: number[]): number => new Set(ticked.filter((i) => i < count)).size;

export const allTracks = (probe: Probe | null | undefined) => (probe?.audio ?? []).map((_, i) => i);

/** Size of the picture after crop and rotation, before the aspect step and scaling. */
export function framedSize(probe: Probe | null | undefined, s: ExportSettings): { w: number; h: number } | null {
  const v = probe?.video;
  if (!v) return null;
  const rot = v.rotation === 90 || v.rotation === 270;
  let w = rot ? v.height : v.width;
  let h = rot ? v.width : v.height;
  if (s.crop) {
    w = Math.max(2, (w - s.crop.left - s.crop.right) & ~1);
    h = Math.max(2, (h - s.crop.top - s.crop.bottom) & ~1);
  }
  return s.rotate === 90 || s.rotate === 270 ? { w: h, h: w } : { w, h };
}

/** Size of the picture after crop, rotation and the aspect step (what resolution is chosen against). */
export function outputFrame(probe: Probe | null | undefined, s: ExportSettings): { w: number; h: number } | null {
  const f = framedSize(probe, s);
  return f && aspectFrame(f, s.effects.aspect, s.effects.fill, s.effects.frame.zoom);
}

export const even = (n: number) => Math.max(2, Math.round(n / 2) * 2);

export function summaryText(s: PlanPreview["summary"] | undefined, goalKind: ExportSettings["goal"]["kind"], copy: boolean, gif: boolean, estimate?: string | null): string {
  if (!s) return "";
  const dims = s.width && s.height ? `${s.width}×${s.height}` : null;
  const fps = s.fps ? `${Math.round(s.fps * 100) / 100} fps` : null;
  const est = estimate ?? (s.estimatedBytes != null ? `≈ ${formatMB(s.estimatedBytes)}` : null);
  const rate = s.videoKbps != null ? formatBitrate(s.videoKbps + (s.audioKbps ?? 0)) : s.audioKbps != null && !dims ? `${s.audioKbps} kbps` : null;
  const encoder = s.encoder !== "CPU" && s.encoder ? s.encoder : null;
  const showRate = (goalKind === "size" || goalKind === "bitrate") && !estimate;
  const parts = copy ? [dims, fps, est, "stream copy"] : gif ? [dims, fps] : [dims, fps, showRate ? rate : null, est, encoder];
  return parts.filter(Boolean).join(" · ");
}

/** "720p" for the short side of the planned frame, or null. */
export const resolvedResolution = (s: PlanPreview["summary"] | undefined): string | null => (s?.width && s.height ? `${Math.min(s.width, s.height)}p` : null);

/** "30 fps" for the planned frame rate, or null. */
export const resolvedFps = (s: PlanPreview["summary"] | undefined): string | null => (s?.fps ? `${Math.round(s.fps * 100) / 100} fps` : null);
