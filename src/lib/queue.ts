import type { ClipEntry, ExportProgress, ExportSettings, FileFailure, Outcome, QueueJob, Summary } from "./api.ts";
import { isLossless } from "./export-prefs.ts";

/** The latest finished export, as the result row shows it. */
export type Result = { outcomes: Outcome[]; entry: ClipEntry | null; copied: boolean; failures: FileFailure[] };

export const isFinished = (j: QueueJob): boolean => j.state !== "waiting" && j.state !== "running";

/** Jobs that wait or run. */
export const unfinished = (jobs: QueueJob[]): number => jobs.filter((j) => !isFinished(j)).length;

export const waiting = (jobs: QueueJob[]): number => jobs.filter((j) => j.state === "waiting").length;

export const runningJob = (jobs: QueueJob[]): QueueJob | null => jobs.find((j) => j.state === "running") ?? null;

/** Share of the whole job done, 0..1 (a job of several files counts its finished files). */
export const overall = (p: ExportProgress): number => (p.items > 1 ? (p.item - 1 + p.percent) / p.items : p.percent);

/** The sidebar's count: `3`, or `3 · 42%` while one runs. */
export function badge(jobs: QueueJob[], progress: ExportProgress | null): string | null {
  const n = unfinished(jobs);
  if (n === 0) return null;
  return progress && runningJob(jobs) ? `${n} · ${Math.floor(overall(progress) * 100)}%` : String(n);
}

/** `+3 queued` for the jobs behind the running one. */
export const queuedLabel = (n: number): string => `+${n} queued`;

/** The job `dir` rows from `id` (clamped); the first or last when nothing is focused. */
export function stepFocus(jobs: QueueJob[], id: string | null, dir: -1 | 1): string | null {
  if (jobs.length === 0) return null;
  const i = jobs.findIndex((j) => j.id === id);
  if (i < 0) return jobs[dir > 0 ? 0 : jobs.length - 1].id;
  return jobs[Math.max(0, Math.min(jobs.length - 1, i + dir))].id;
}

/** Where focus goes when `id` leaves the list: the row that takes its place, else the one before. */
export function focusAfterLeave(jobs: QueueJob[], id: string): string | null {
  const i = jobs.findIndex((j) => j.id === id);
  const rest = jobs.filter((j) => j.id !== id);
  return rest.length === 0 ? null : rest[Math.min(Math.max(i, 0), rest.length - 1)].id;
}

/** Whether a waiting job has another waiting job on that side to swap with. */
export function canMove(jobs: QueueJob[], id: string, dir: -1 | 1): boolean {
  const i = jobs.findIndex((j) => j.id === id);
  if (i < 0 || jobs[i].state !== "waiting") return false;
  return (dir < 0 ? jobs.slice(0, i) : jobs.slice(i + 1)).some((j) => j.state === "waiting");
}

export const canRetry = (j: QueueJob): boolean => j.state === "failed" || j.state === "cancelled";

/** Every file a finished job made. */
export const outputs = (j: QueueJob): string[] => (j.outcomes ?? []).map((o) => o.output);

/** What a goal is called in the export bar. */
export function goalLabel(s: Pick<ExportSettings, "goal" | "resolution" | "fps" | "width" | "height">): string {
  if (isLossless(s)) return "Visually lossless";
  const g = s.goal;
  switch (g.kind) {
    case "size":
      return `Under ${g.mb} MB`;
    case "quality":
      return `${g.level[0].toUpperCase()}${g.level.slice(1)} quality`;
    case "crf":
      return `CRF ${g.value}`;
    case "bitrate":
      return `${g.kbps} kbps`;
    case "copy":
      return "Original quality";
  }
}

/** A job's settings in a few words, like the export bar's summary: `1080×462 · 30 fps · Under 10 MB`. */
export function jobSummary(s: Summary | null | undefined, settings: ExportSettings, files = 1): string {
  const fixed = /^\d+$/.test(settings.resolution) ? `${settings.resolution}p` : null;
  const dims = s?.width && s.height ? `${s.width}×${s.height}` : fixed;
  const rate = s?.fps ? `${Math.round(s.fps * 100) / 100} fps` : /^\d+$/.test(settings.fps) ? `${settings.fps} fps` : null;
  const copy = settings.goal.kind === "copy";
  return [files > 1 ? `${files} files` : null, copy ? null : dims, copy ? null : rate, goalLabel(settings)].filter(Boolean).join(" · ");
}
