import { listen } from "@tauri-apps/api/event";
import { CircleCheck, Clipboard, ExternalLink, FolderOpen, X } from "lucide-react";
import { type Ref, useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState } from "react";
import { toast } from "sonner";
import type { Selection } from "@/components/timeline";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Kbd } from "@/components/ui/misc";
import { Progress } from "@/components/ui/progress";
import { Select, SelectContent, SelectItem, SelectSeparator, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Tooltip } from "@/components/ui/tooltip";
import {
  type AudioSel, api, type ClipEntry, errorText, type ExportEvent, type ExportOptions, type ExportPrefs, type ExportProgress,
  type Format, fileUrl, type MediaInfo, type Outcome, type PlanPreview, type SizePreset, type ToolsStatus,
} from "@/lib/api";
import { formatBitrate, formatMB, formatTime } from "@/lib/time";
import { formatEta } from "@/lib/utils";

export interface ExportHandle {
  start(): void;
}

export const DEFAULT_PREFS: ExportPrefs = { goal: { kind: "size", mb: 10 }, resolution: "auto", fps: "auto", format: "mp4-h264", audio: "mix" };

const FORMATS: { value: Format; label: string; help: string }[] = [
  { value: "mp4-h264", label: "MP4 · H.264", help: "The safe choice. Discord plays it in the chat." },
  { value: "mp4-h265", label: "MP4 · H.265", help: "Smaller than H.264 at the same quality; not every browser or app plays it." },
  { value: "mp4-av1", label: "MP4 · AV1", help: "Smallest at the same quality, slowest to make; older devices may not play it." },
  { value: "webm-vp9", label: "WebM · VP9", help: "VP9 with Opus audio. Good quality per MB, slower to make." },
  { value: "gif", label: "GIF", help: "No sound, loops, large files. Best for a few seconds." },
  { value: "mp3", label: "MP3 audio", help: "Just the sound." },
  { value: "m4a", label: "M4A audio", help: "Just the sound, as AAC." },
];
const COPY_HELP = "No re-encode: instant and original quality, but cuts snap to the nearest keyframe before the in point.";

const RESOLUTIONS = ["1440", "1080", "720", "480", "360"];
const FRAME_RATES = ["60", "30", "24", "15"];

function goalValue(g: ExportPrefs["goal"], presets: SizePreset[]): string {
  if (g.kind === "size") return presets.some((p) => p.mb === g.mb) ? `size:${g.mb}` : "custom";
  if (g.kind === "quality") return `quality:${g.level}`;
  return "copy";
}

type Job = { id: string; progress: ExportProgress | null };
type Result = { outcome: Outcome; entry: ClipEntry | null; copied: boolean };

export function ExportBar({
  ref,
  media,
  sel,
  prefs,
  onPrefs,
  tools,
  gpu,
  presets,
  exportDir,
  ready,
  onExported,
}: {
  ref: Ref<ExportHandle>;
  media: MediaInfo | null;
  sel: Selection;
  prefs: ExportPrefs;
  onPrefs: (p: ExportPrefs) => void;
  tools: ToolsStatus | null;
  gpu: boolean;
  presets: SizePreset[];
  exportDir: string;
  ready: boolean;
  onExported: (o: Outcome) => void;
}) {
  const [audio, setAudio] = useState<AudioSel>({ kind: prefs.audio });
  const [name, setName] = useState("");
  const [customMb, setCustomMb] = useState(prefs.goal.kind === "size" ? String(prefs.goal.mb) : "25");
  const [preview, setPreview] = useState<PlanPreview | null>(null);
  const [job, setJob] = useState<Job | null>(null);
  const [result, setResult] = useState<Result | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const jobRef = useRef<string | null>(null);

  const probe = media?.probe ?? null;
  const tracks = probe?.audio ?? [];
  const unavailable = useMemo(() => new Map((tools?.formats ?? []).map((f) => [f.format, f.unavailable])), [tools]);

  // A new file: fresh name and track choice.
  useEffect(() => {
    setName(media?.defaultName ?? "");
    setAudio({ kind: prefs.audio });
    setFailure(null);
  }, [media?.path]);

  const options: ExportOptions | null = useMemo(
    () =>
      media
        ? { start: sel.start, end: sel.end, goal: prefs.goal, resolution: prefs.resolution, fps: prefs.fps, format: prefs.format, audio, gpu }
        : null,
    [media, sel.start, sel.end, prefs, audio, gpu],
  );

  // Live plan preview (debounced).
  useEffect(() => {
    if (!media || !options || !ready) {
      setPreview(null);
      return;
    }
    let stale = false;
    const t = setTimeout(() => {
      api
        .planExport(media.path, options)
        .then((p) => !stale && setPreview(p))
        .catch((e) => !stale && setPreview({ summary: null, ext: null, error: errorText(e) }));
    }, 120);
    return () => {
      stale = true;
      clearTimeout(t);
    };
  }, [media, options, ready]);

  useEffect(() => {
    const un = listen<ExportEvent>("export", async ({ payload: e }) => {
      if (e.id !== jobRef.current) return;
      if (e.state === "running") {
        setJob({ id: e.id, progress: e.progress ?? null });
        return;
      }
      jobRef.current = null;
      setJob(null);
      if (e.state === "done" && e.outcome) {
        const outcome = e.outcome;
        setResult({ outcome, entry: null, copied: e.copied });
        onExported(outcome);
        if (e.copied) toast.success("Copied to the clipboard", { description: "Ready to paste into Discord or a folder." });
        else toast.success("Export finished", { description: outcome.output });
        if (outcome.note) toast.warning(outcome.note);
        api.clipEntry(outcome.output).then((entry) => setResult((r) => (r?.outcome.output === outcome.output ? { ...r, entry } : r))).catch(() => {});
      } else if (e.state === "failed") {
        setFailure(e.error ?? "Export failed");
        toast.error("Export failed", { description: e.error });
      }
    });
    return () => {
      void un.then((f) => f());
    };
  }, [onExported]);

  const blocked = !media || !ready || !!job || !preview?.summary;
  const start = useCallback(async () => {
    if (blocked || !media || !options) return;
    setFailure(null);
    setResult(null);
    try {
      const id = await api.startExport(media.path, options, name || media.defaultName);
      jobRef.current = id;
      setJob({ id, progress: null });
    } catch (e) {
      setFailure(errorText(e));
    }
  }, [blocked, media, options, name]);
  useImperativeHandle(ref, () => ({ start: () => void start() }), [start]);

  const setGoal = (v: string) => {
    if (v === "copy") onPrefs({ ...prefs, goal: { kind: "copy" } });
    else if (v === "custom") {
      const mb = Number.parseFloat(customMb);
      onPrefs({ ...prefs, goal: { kind: "size", mb: mb > 0 ? mb : 25 } });
    } else if (v.startsWith("size:")) onPrefs({ ...prefs, goal: { kind: "size", mb: Number(v.slice(5)) } });
    else if (v.startsWith("quality:")) onPrefs({ ...prefs, goal: { kind: "quality", level: v.slice(8) as "high" } });
  };
  const goal = goalValue(prefs.goal, presets);
  const copy = prefs.goal.kind === "copy";
  const gif = prefs.format === "gif";
  const audioOnly = prefs.format === "mp3" || prefs.format === "m4a";
  const video = probe?.video;
  const srcShort = video ? Math.min(video.width, video.height) : 0;
  const s = preview?.summary;
  const ext = preview?.ext ?? (copy ? "" : prefs.format === "webm-vp9" ? "webm" : gif ? "gif" : audioOnly ? prefs.format : "mp4");
  const audioValue = audio.kind === "track" ? `track:${audio.index}` : audio.kind;
  const formatHelp = copy ? COPY_HELP : FORMATS.find((f) => f.value === prefs.format)?.help;

  return (
    <div className="@container flex shrink-0 flex-col gap-2 border-t border-line px-3 py-2">
      {result && (
        <ResultRow result={result} onDismiss={() => setResult(null)} />
      )}
      <div className="flex flex-wrap items-center gap-2">
        <Select value={goal} onValueChange={setGoal}>
          <SelectTrigger className="w-40" aria-label="Goal">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {presets.map((p) => (
              <SelectItem key={p.mb} value={`size:${p.mb}`} description={p.note}>
                Under {p.mb} MB
              </SelectItem>
            ))}
            <SelectItem value="custom" description="Any size you type">
              Custom size
            </SelectItem>
            <SelectSeparator />
            <SelectItem value="quality:high">High quality</SelectItem>
            <SelectItem value="quality:medium">Medium quality</SelectItem>
            <SelectItem value="quality:low">Low quality</SelectItem>
            <SelectSeparator />
            <SelectItem value="copy" description="Instant; cuts snap to keyframes">
              Original quality
            </SelectItem>
          </SelectContent>
        </Select>
        {goal === "custom" && (
          <div className="flex items-center gap-1">
            <Input
              className="w-16 tabular"
              inputMode="decimal"
              aria-label="Size in MB"
              value={customMb}
              onChange={(e) => {
                setCustomMb(e.target.value);
                const mb = Number.parseFloat(e.target.value);
                if (mb > 0) onPrefs({ ...prefs, goal: { kind: "size", mb } });
              }}
            />
            <span className="text-xs text-fg-muted">MB</span>
          </div>
        )}
        <Select value={prefs.format} onValueChange={(v) => onPrefs({ ...prefs, format: v as Format })} disabled={copy}>
          <SelectTrigger className="w-32" aria-label="Format">
            {copy ? <span className="truncate">Same as source</span> : <SelectValue />}
          </SelectTrigger>
          <SelectContent>
            {FORMATS.map((f) => (
              <SelectItem key={f.value} value={f.value} disabled={!!unavailable.get(f.value)} description={unavailable.get(f.value) ?? f.help}>
                {f.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Select value={prefs.resolution} onValueChange={(v) => onPrefs({ ...prefs, resolution: v })} disabled={copy || audioOnly}>
          <SelectTrigger className="w-24" aria-label="Resolution">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="auto" description={gif ? "480 px wide" : prefs.goal.kind === "size" ? "Lower when the size needs it" : "Same as the source"}>
              Auto
            </SelectItem>
            <SelectItem value="source">Source</SelectItem>
            {RESOLUTIONS.map((r) => (
              <SelectItem key={r} value={r} disabled={srcShort > 0 && Number(r) > srcShort}>
                {r}p
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Select value={prefs.fps} onValueChange={(v) => onPrefs({ ...prefs, fps: v })} disabled={copy || audioOnly}>
          <SelectTrigger className="w-24" aria-label="Frame rate">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="auto" description={gif ? "15 fps" : "Up to 60; lower when the size needs it"}>
              Auto fps
            </SelectItem>
            <SelectItem value="source">Source fps</SelectItem>
            {FRAME_RATES.map((f) => (
              <SelectItem key={f} value={f} disabled={!!video && Number(f) > Math.round(video.fps)}>
                {f} fps
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Select
          value={audioValue}
          onValueChange={(v) => {
            const next: AudioSel = v.startsWith("track:") ? { kind: "track", index: Number(v.slice(6)) } : { kind: v as "mix" | "mute" };
            setAudio(next);
            if (next.kind !== "track") onPrefs({ ...prefs, audio: next.kind });
          }}
          disabled={gif || tracks.length === 0}
        >
          <SelectTrigger className="w-32" aria-label="Audio">
            {tracks.length === 0 || gif ? <span className="truncate">No audio</span> : <SelectValue />}
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="mix">{tracks.length > 1 ? `Mix ${tracks.length} tracks` : "Keep audio"}</SelectItem>
            {tracks.length > 1 &&
              tracks.map((t, i) => (
                <SelectItem key={`${i}-${t.codec}`} value={`track:${i}`}>
                  {t.title ? `Track ${i + 1} · ${t.title}` : `Track ${i + 1}`}
                </SelectItem>
              ))}
            <SelectItem value="mute">Mute</SelectItem>
          </SelectContent>
        </Select>
      </div>
      {job ? (
        <ProgressRow job={job} onCancel={() => void api.cancelExport(job.id)} />
      ) : (
        <div className="flex h-7 min-w-0 items-center gap-3">
          <div className="min-w-0 flex-1 truncate text-xs text-fg-muted" title={[summaryText(s, prefs, copy, gif), formatHelp].filter(Boolean).join(" · ")}>
            {failure ? (
              <span className="text-danger" data-selectable>
                {failure}
              </span>
            ) : preview?.error ? (
              <span className="text-warning">{preview.error}</span>
            ) : (
              <>
                <span className="text-fg tabular">{summaryText(s, prefs, copy, gif)}</span>
                {formatHelp && <span className="hidden @3xl:inline"> · {formatHelp}</span>}
              </>
            )}
          </div>
          {!failure && !preview?.error && s?.copyFits && !copy && (
            <Tooltip label={`The selection is ${formatMB(s.copyBytes ?? 0)} as it is. Export it without re-encoding: instant, original quality, cut at keyframes.`}>
              <Button variant="ghost" size="sm" className="shrink-0 text-accent hover:text-accent" onClick={() => onPrefs({ ...prefs, goal: { kind: "copy" } })}>
                Fits as is
              </Button>
            </Tooltip>
          )}
          <div className="flex shrink-0 items-center">
            <Input
              className="w-36 rounded-r-none @2xl:w-48 @3xl:w-56"
              aria-label="File name"
              value={name}
              placeholder={media?.defaultName ?? "File name"}
              disabled={!media}
              onChange={(e) => setName(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && void start()}
            />
            <span className="flex h-7 items-center rounded-r-md border border-l-0 border-line-strong bg-app px-2 text-xs text-fg-muted">
              .{ext || "…"}
            </span>
            <Tooltip label={`Saved in ${exportDir}`}>
              <Button variant="ghost" size="icon" aria-label="Open export folder" onClick={() => void api.ensureDir(exportDir).then(() => api.openPath(exportDir)).catch((e) => toast.error(errorText(e)))}>
                <FolderOpen />
              </Button>
            </Tooltip>
            <Tooltip label={<>Export <Kbd>Ctrl</Kbd> <Kbd>E</Kbd></>}>
              <Button variant="primary" className="ml-2" disabled={blocked} onClick={() => void start()}>
                Export
              </Button>
            </Tooltip>
          </div>
        </div>
      )}
    </div>
  );
}

function summaryText(s: PlanPreview["summary"] | undefined, prefs: ExportPrefs, copy: boolean, gif: boolean): string {
  if (!s) return "";
  const dims = s.width && s.height ? `${s.width}×${s.height}` : null;
  const fps = s.fps ? `${Math.round(s.fps * 100) / 100} fps` : null;
  const est = s.estimatedBytes != null ? `${s.estimateExact ? "≈" : "about"} ${formatMB(s.estimatedBytes)}` : null;
  const rate = s.videoKbps != null ? formatBitrate(s.videoKbps + (s.audioKbps ?? 0)) : s.audioKbps != null && !dims ? `${s.audioKbps} kbps` : null;
  const parts = copy
    ? [dims, fps, est, "no re-encode"]
    : gif
      ? [dims, fps, "size depends on the content"]
      : [dims, fps, prefs.goal.kind === "size" ? rate : null, est, s.encoder !== "CPU" && s.encoder ? s.encoder : null];
  return parts.filter(Boolean).join(" · ");
}

function ProgressRow({ job, onCancel }: { job: Job; onCancel: () => void }) {
  const p = job.progress;
  return (
    <div className="flex h-7 items-center gap-3">
      <span className="w-36 shrink-0 truncate text-xs text-fg">{p?.stage ?? "Starting"}</span>
      <Progress value={p ? p.percent : null} className="flex-1" />
      <span className="w-10 shrink-0 text-right text-xs text-fg tabular">{p ? `${Math.floor(p.percent * 100)}%` : ""}</span>
      <span className="hidden w-12 shrink-0 text-right text-xs text-fg-muted tabular @xl:inline">{p?.speed ? `${p.speed.toFixed(1)}×` : ""}</span>
      <span className="hidden w-16 shrink-0 text-right text-xs text-fg-muted tabular @xl:inline">{p?.eta != null ? formatEta(p.eta) : ""}</span>
      <Button variant="ghost" size="sm" onClick={onCancel}>
        Cancel
      </Button>
    </div>
  );
}

function ResultRow({ result, onDismiss }: { result: Result; onDismiss: () => void }) {
  const o = result.outcome;
  const name = o.output.split(/[\\/]/).pop() ?? o.output;
  const act = (f: () => Promise<void>, ok?: string) => () => {
    f()
      .then(() => ok && toast.success(ok))
      .catch((e) => toast.error(errorText(e)));
  };
  return (
    <div className="flex h-12 min-w-0 items-center gap-3 rounded-md border border-line bg-raised px-2">
      <div className="h-9 w-16 shrink-0 overflow-hidden rounded-sm bg-active">
        {result.entry?.thumb && <img src={fileUrl(result.entry.thumb)} alt="" className="size-full object-cover" />}
      </div>
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="flex items-center gap-1 truncate text-sm text-fg" title={o.output}>
          <CircleCheck className="size-3.5 shrink-0 text-success" />
          <span className="truncate">{name}</span>
        </span>
        <span className="truncate text-2xs text-fg-muted tabular">
          {formatMB(o.size)} · {formatTime(o.length)}
          {result.copied ? " · copied to the clipboard" : ""}
          {o.retries > 0 ? ` · ${o.retries + 1} tries to fit` : ""}
        </span>
      </div>
      <div className="flex shrink-0 items-center gap-1">
        <Button size="sm" variant="secondary" onClick={act(() => api.copyFile(o.output), "Copied to the clipboard")}>
          <Clipboard />
          <span className="hidden @lg:inline">Copy file</span>
        </Button>
        <Tooltip label="Show in folder">
          <Button size="icon-sm" variant="ghost" aria-label="Show in folder" onClick={act(() => api.reveal(o.output))}>
            <FolderOpen />
          </Button>
        </Tooltip>
        <Tooltip label="Open">
          <Button size="icon-sm" variant="ghost" aria-label="Open" onClick={act(() => api.openPath(o.output))}>
            <ExternalLink />
          </Button>
        </Tooltip>
        <Tooltip label="Dismiss">
          <Button size="icon-sm" variant="ghost" aria-label="Dismiss" onClick={onDismiss}>
            <X />
          </Button>
        </Tooltip>
      </div>
    </div>
  );
}
