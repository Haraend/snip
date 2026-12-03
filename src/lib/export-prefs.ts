import type { AudioTrack, Container, ExportPrefs, ExportSettings, Format, PlanPreview, Probe, SavedPreset } from "@/lib/api";
import { formatBitrate, formatMB } from "@/lib/time";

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
};

export const DEFAULT_PREFS: ExportPrefs = { ...DEFAULT_SETTINGS, presets: [], reelFade: { on: false, seconds: 0.5 } };

const KEYS = Object.keys(DEFAULT_SETTINGS) as (keyof ExportSettings)[];

/** The export settings out of the saved prefs (drops the preset list and anything stale). */
export function settingsOf(p: ExportSettings): ExportSettings {
  const out: Record<string, unknown> = {};
  for (const k of KEYS) out[k] = p[k];
  return out as unknown as ExportSettings;
}

export function sameSettings(a: ExportSettings, b: ExportSettings): boolean {
  return JSON.stringify(settingsOf(a)) === JSON.stringify(settingsOf(b));
}

export const BUILTIN_PRESETS: SavedPreset[] = [10, 50, 500].map((mb) => ({
  name: `Under ${mb} MB`,
  settings: { ...DEFAULT_SETTINGS, goal: { kind: "size", mb } },
}));

export const FORMATS: { value: Format; label: string; codec: "h264" | "h265" | "av1" | "vp9" | null }[] = [
  { value: "mp4-h264", label: "MP4 · H.264", codec: "h264" },
  { value: "mp4-h265", label: "MP4 · H.265", codec: "h265" },
  { value: "mp4-av1", label: "MP4 · AV1", codec: "av1" },
  { value: "webm-vp9", label: "WebM · VP9", codec: "vp9" },
  { value: "gif", label: "GIF", codec: null },
  { value: "mp3", label: "MP3", codec: null },
  { value: "m4a", label: "M4A", codec: null },
];

export const NOT_IN_BUILD = "not in this ffmpeg build";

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

/** Compact state of the track menu: All tracks, Tracks 1+3, Track 2, No audio. */
export function trackSummary(count: number, ticked: number[]): string {
  const sel = [...new Set(ticked)].filter((i) => i < count).sort((a, b) => a - b);
  if (count === 0 || sel.length === 0) return "No audio";
  if (sel.length === 1) return count === 1 ? "Track 1" : `Track ${sel[0] + 1}`;
  if (sel.length === count) return "All tracks";
  return `Tracks ${sel.map((i) => i + 1).join("+")}`;
}

export const allTracks = (probe: Probe | null | undefined) => (probe?.audio ?? []).map((_, i) => i);

/** Output size of the picture after crop and rotation, before scaling. */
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
