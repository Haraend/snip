import { useEffect, useState } from "react";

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

export function applyTheme(pref: ThemePref = getThemePref()) {
  document.documentElement.dataset.theme = resolve(pref);
}

const CHANGED = "theme-pref";

/** System -> dark -> light -> system; every useTheme follows. */
export function cycleTheme() {
  const next: Record<ThemePref, ThemePref> = { system: "dark", dark: "light", light: "system" };
  const pref = next[getThemePref()];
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
    const mq = window.matchMedia("(prefers-color-scheme: light)");
    const onChange = () => applyTheme(pref);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, [pref]);
  return { pref, setPref, resolved: resolve(pref) };
}
