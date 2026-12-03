/** 64.25 -> "1:04.2", 3723.4 -> "1:02:03.4". Truncates (a time shown never lies ahead of the frame). */
export function formatTime(seconds: number, decimals = 1): string {
  if (!Number.isFinite(seconds) || seconds < 0) seconds = 0;
  const scale = 10 ** decimals;
  const total = Math.floor(seconds * scale + 1e-6) / scale;
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total - h * 3600 - m * 60;
  const sec = decimals > 0 ? s.toFixed(decimals).padStart(decimals + 3, "0") : String(Math.floor(s)).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
}

/** Megabytes the way Discord counts them (10^6 bytes). */
export function formatMB(bytes: number): string {
  const mb = bytes / 1e6;
  if (mb < 0.1) return `${Math.max(1, Math.round(bytes / 1e3))} kB`;
  return `${mb >= 100 ? mb.toFixed(0) : mb.toFixed(1)} MB`;
}

export function formatAgo(ms: number, now = Date.now()): string {
  const d = (now - ms) / 1000;
  if (d < 60) return "Just now";
  if (d < 3600) return `${Math.floor(d / 60)} min ago`;
  if (d < 86400) return `${Math.floor(d / 3600)} h ago`;
  if (d < 172800) return "Yesterday";
  const date = new Date(ms);
  const sameYear = date.getFullYear() === new Date(now).getFullYear();
  return date.toLocaleDateString(undefined, sameYear ? { month: "short", day: "numeric" } : { year: "numeric", month: "short", day: "numeric" });
}

export function formatBitrate(kbps: number): string {
  return kbps >= 1000 ? `${(kbps / 1000).toFixed(1)} Mbps` : `${Math.round(kbps)} kbps`;
}

/** A tick spacing (seconds) giving labels at least `minPx` apart. */
export function tickStep(duration: number, widthPx: number, minPx = 72): number {
  const steps = [0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600];
  const perPx = duration / Math.max(1, widthPx);
  return steps.find((s) => s / perPx >= minPx) ?? 7200;
}
