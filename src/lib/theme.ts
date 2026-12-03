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

export function useTheme() {
  const [pref, setPref] = useState<ThemePref>(getThemePref);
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
