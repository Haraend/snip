import { useEffect, useState } from "react";
import { normalizePref, resolveAccent } from "./accent.ts";

export type ThemePref = "system" | "dark" | "light";
const KEY = "theme";

function resolve(pref: ThemePref): "dark" | "light" {
  if (pref !== "system") return pref;
  return window.matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
}

export function getThemePref(): ThemePref {
  const v = localStorage.getItem(KEY);
  return v === "dark" || v === "light" ? v : "system";
}

const ACCENT_KEY = "accent";
const ACCENT_CHANGED = "accent-pref";

/** A preset id or a custom "#rrggbb". */
export function getAccentPref(): string {
  return normalizePref(localStorage.getItem(ACCENT_KEY));
}

export function applyTheme(pref: ThemePref = getThemePref()) {
  const mode = resolve(pref);
  document.documentElement.dataset.theme = mode;
  const a = resolveAccent(getAccentPref(), mode);
  const st = document.documentElement.style;
  st.setProperty("--accent", a.accent);
  st.setProperty("--accent-hover", a.hover);
  st.setProperty("--accent-fg", a.fg);
}

export function setAccentPref(v: string) {
  localStorage.setItem(ACCENT_KEY, normalizePref(v));
  applyTheme();
  window.dispatchEvent(new Event(ACCENT_CHANGED));
}

export function useAccent() {
  const [pref, setPref] = useState(getAccentPref);
  useEffect(() => {
    const sync = () => setPref(getAccentPref());
    window.addEventListener(ACCENT_CHANGED, sync);
    return () => window.removeEventListener(ACCENT_CHANGED, sync);
  }, []);
  return pref;
}

const CHANGED = "theme-pref";

/** What a mode is called in tooltips. */
export const THEME_NAMES: Record<ThemePref, string> = { system: "System", light: "Light", dark: "Dark" };

const NEXT: Record<ThemePref, ThemePref> = { system: "light", light: "dark", dark: "system" };

/** The mode after `pref` in the cycle System, Light, Dark. */
export const nextTheme = (pref: ThemePref): ThemePref => NEXT[pref];

/** Steps the mode one along the cycle; every useTheme follows. */
export function cycleTheme() {
  const pref = nextTheme(getThemePref());
  if (pref === "system") localStorage.removeItem(KEY);
  else localStorage.setItem(KEY, pref);
  applyTheme(pref);
  window.dispatchEvent(new Event(CHANGED));
}

export function useTheme() {
  const [pref, setPref] = useState<ThemePref>(getThemePref);
  useEffect(() => {
    const sync = () => setPref(getThemePref());
    window.addEventListener(CHANGED, sync);
    return () => window.removeEventListener(CHANGED, sync);
  }, []);
  useEffect(() => {
    if (pref === "system") localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, pref);
    applyTheme(pref);
    window.dispatchEvent(new Event(CHANGED));
    const mq = window.matchMedia("(prefers-color-scheme: light)");
    const onChange = () => applyTheme(pref);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, [pref]);
  return { pref, setPref, resolved: resolve(pref) };
}
