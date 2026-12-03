export type Mode = "dark" | "light";

export type Preset = { id: string; name: string; hex: string };

/** Silver is neutral and flips with the theme; see `silver`. */
export const SILVER_ID = "silver";
export const DEFAULT_ACCENT = SILVER_ID;

const silver: Record<Mode, string> = { dark: "#e6e6e8", light: "#1a1b1e" };

export const PRESETS: Preset[] = [
  { id: SILVER_ID, name: "Silver", hex: silver.dark },
  { id: "blue", name: "Blue", hex: "#3e7bd8" },
  { id: "teal", name: "Teal", hex: "#1f9d8f" },
  { id: "green", name: "Green", hex: "#3fa35c" },
  { id: "amber", name: "Amber", hex: "#e0a02e" },
  { id: "orange", name: "Orange", hex: "#e07a3a" },
  { id: "red", name: "Red", hex: "#d9484d" },
  { id: "pink", name: "Pink", hex: "#d9568f" },
  { id: "purple", name: "Purple", hex: "#a43fb1" },
];

const DARK_TEXT = "#0f1011";
const LIGHT_TEXT = "#ffffff";

/** "#abc", "abc", "#aabbcc" -> "#aabbcc"; anything else -> null. */
export function parseHex(s: string): string | null {
  const m = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(s.trim());
  if (!m) return null;
  let h = m[1].toLowerCase();
  if (h.length === 3) h = [...h].map((c) => c + c).join("");
  return `#${h}`;
}

function rgb(hex: string): [number, number, number] {
  const n = Number.parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function toHex([r, g, b]: [number, number, number]): string {
  return `#${[r, g, b].map((v) => Math.round(v).toString(16).padStart(2, "0")).join("")}`;
}

/** WCAG relative luminance, 0..1. */
export function luminance(hex: string): number {
  const [r, g, b] = rgb(hex).map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** Text colour on the accent: whichever of near-black and white contrasts more. */
export function foregroundFor(hex: string): string {
  return contrast(hex, DARK_TEXT) >= contrast(hex, LIGHT_TEXT) ? DARK_TEXT : LIGHT_TEXT;
}

function mix(hex: string, to: [number, number, number], t: number): string {
  const c = rgb(hex);
  return toHex(c.map((v, i) => v + (to[i] - v) * t) as [number, number, number]);
}

/** Hover is lighter in the dark theme and darker in the light theme; white and black stay put on the edge. */
export function hoverFor(hex: string, mode: Mode): string {
  const l = luminance(hex);
  const up = mode === "dark";
  if (up && l > 0.7) return mix(hex, [255, 255, 255], 0.6);
  if (!up && l < 0.05) return mix(hex, [255, 255, 255], 0.15);
  return up ? mix(hex, [255, 255, 255], 0.12) : mix(hex, [0, 0, 0], 0.12);
}

export type Accent = { accent: string; hover: string; fg: string };

/** `pref` is a preset id or a custom "#rrggbb"; anything unknown is the default. */
export function resolveAccent(pref: string, mode: Mode): Accent {
  const preset = PRESETS.find((p) => p.id === pref);
  const hex = pref === SILVER_ID || (!preset && !parseHex(pref)) ? silver[mode] : (preset?.hex ?? (parseHex(pref) as string));
  return { accent: hex, hover: hoverFor(hex, mode), fg: foregroundFor(hex) };
}

/** Normalised stored value: a preset id, a custom hex, or the default. */
export function normalizePref(v: string | null): string {
  if (!v) return DEFAULT_ACCENT;
  if (PRESETS.some((p) => p.id === v)) return v;
  return parseHex(v) ?? DEFAULT_ACCENT;
}
