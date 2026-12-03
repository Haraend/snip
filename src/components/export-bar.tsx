import { listen } from "@tauri-apps/api/event";
import { CircleCheck, Clipboard, ExternalLink, FolderOpen, SlidersHorizontal, X } from "lucide-react";
import { type Ref, useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState } from "react";
import { toast } from "sonner";
import { AudioTracksMenu } from "@/components/audio-tracks";
import { ExportDialog } from "@/components/export-dialog";
import type { Selection } from "@/components/timeline";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Kbd } from "@/components/ui/misc";
import { Progress } from "@/components/ui/progress";
import { Select, SelectContent, SelectItem, SelectSeparator, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Tooltip } from "@/components/ui/tooltip";
import {
  api, type ClipEntry, errorText, type ExportEvent, type ExportOptions, type ExportPrefs, type ExportProgress, type Format, fileUrl, type Goal,
  type MediaInfo, type Outcome, type PlanPreview, type SizePreset, type ToolsStatus,
} from "@/lib/api";
import { allTracks, BUILTIN_PRESETS, FORMATS, isAudioFormat, NOT_IN_BUILD, settingsOf, summaryText } from "@/lib/export-prefs";
import { formatMB, formatTime } from "@/lib/time";
import { formatEta } from "@/lib/utils";

export interface ExportHandle {
  start(): void;
}

const RESOLUTIONS = ["1440", "1080", "720", "480", "360"];
const FRAME_RATES = ["60", "30", "24", "15"];

function goalValue(g: Goal, presets: SizePreset[]): string {
  if (g.kind === "size") return presets.some((p) => p.mb === g.mb) ? `size:${g.mb}` : "custom";
  if (g.kind === "quality") return `quality:${g.level}`;
  return g.kind;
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
  outputDir,
  onExportDir,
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
  outputDir: string | null;
  onExportDir: (dir: string | null) => void;
  ready: boolean;
  onExported: (o: Outcome) => void;
}) {
  const [picked, setPicked] = useState<{ path: string | null; tracks: number[] }>({ path: null, tracks: [] });
  const [name, setName] = useState("");
  const [customMb, setCustomMb] = useState(prefs.goal.kind === "size" ? String(prefs.goal.mb) : "25");
  const [preview, setPreview] = useState<PlanPreview | null>(null);
  const [job, setJob] = useState<Job | null>(null);
  const [result, setResult] = useState<Result | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [dialog, setDialog] = useState(false);
  const jobRef = useRef<string | null>(null);

  const probe = media?.probe ?? null;
  const tracks = probe?.audio ?? [];
  // Every track is ticked until the user changes it for this file.
  const ticked = picked.path === media?.path ? picked.tracks : allTracks(probe);
  const setTicked = (t: number[]) => setPicked({ path: media?.path ?? null, tracks: t });
  const unavailable = useMemo(() => new Map((tools?.formats ?? []).map((f) => [f.format, f.unavailable])), [tools]);

  // A new file: fresh name.
  useEffect(() => {
    setName(media?.defaultName ?? "");
    setFailure(null);
  }, [media?.path]);

  const options: ExportOptions | null = useMemo(
    () => (media ? { ...settingsOf(prefs), start: sel.start, end: sel.end, audio: ticked, gpu } : null),
    // biome-ignore lint/correctness/useExhaustiveDependencies: `ticked` is derived from picked and media
    [media, sel.start, sel.end, prefs, picked, gpu],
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
        .catch((e) => !stale && setPreview({ summary: null, ext: null, command: null, error: errorText(e) }));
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
        if (e.copied) toast.success("Copied to clipboard", { description: outcome.output });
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
  const start = useCallback(
    async (goal?: Goal) => {
      if (blocked || !media || !options) return;
      setFailure(null);
      setResult(null);
      try {
        const id = await api.startExport(media.path, goal ? { ...options, goal } : options, name || media.defaultName);
        jobRef.current = id;
        setJob({ id, progress: null });
      } catch (e) {
        setFailure(errorText(e));
      }
    },
    [blocked, media, options, name],
  );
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
  const audioOnly = isAudioFormat(prefs.format);
  const video = probe?.video;
  const srcShort = video ? Math.min(video.width, video.height) : 0;
  const s = preview?.summary;
  const ext = preview?.ext ?? (copy ? "" : prefs.format === "webm-vp9" ? "webm" : gif ? "gif" : audioOnly ? prefs.format : "mp4");
  const customSize = prefs.width != null || prefs.height != null;
  const customFps = !["auto", "source", ...FRAME_RATES].includes(prefs.fps);
  const allPresets = [...BUILTIN_PRESETS, ...prefs.presets];
  const summary = summaryText(s, prefs.goal.kind, copy, gif);

  return (
    <div className="@container flex shrink-0 flex-col gap-2 border-t border-line px-3 py-2">
      {result && <ResultRow result={result} onDismiss={() => setResult(null)} />}
      <div className="flex flex-wrap items-center gap-2">
        {/* Built-in presets are the size goals next to this; the picker is for saved ones. */}
        {prefs.presets.length > 0 && (
          <Select value="" onValueChange={(v) => onPrefs({ ...prefs, ...allPresets.find((p) => p.name === v)?.settings })}>
            <SelectTrigger className="w-24" aria-label="Preset">
              <SelectValue placeholder="Presets" />
            </SelectTrigger>
            <SelectContent>
              {BUILTIN_PRESETS.map((p) => (
                <SelectItem key={p.name} value={p.name}>
                  {p.name}
                </SelectItem>
              ))}
              {prefs.presets.length > 0 && <SelectSeparator />}
              {prefs.presets.map((p) => (
                <SelectItem key={p.name} value={p.name}>
                  {p.name}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        )}
        <Select value={goal} onValueChange={setGoal}>
          <SelectTrigger className="w-32" aria-label="Goal">
            {prefs.goal.kind === "crf" ? (
              <span className="truncate">CRF {prefs.goal.value}</span>
            ) : prefs.goal.kind === "bitrate" ? (
              <span className="truncate">{prefs.goal.kbps} kbps</span>
            ) : (
              <SelectValue />
            )}
          </SelectTrigger>
          <SelectContent>
            {presets.map((p) => (
              <SelectItem key={p.mb} value={`size:${p.mb}`}>
                Under {p.mb} MB
              </SelectItem>
            ))}
            <SelectItem value="custom">Custom size</SelectItem>
            <SelectSeparator />
            <SelectItem value="quality:high">High quality</SelectItem>
            <SelectItem value="quality:medium">Medium quality</SelectItem>
            <SelectItem value="quality:low">Low quality</SelectItem>
            <SelectSeparator />
            <SelectItem value="copy">Original quality</SelectItem>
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
        <Select value={prefs.format} onValueChange={(v) => onPrefs({ ...prefs, format: v as Format, container: null })} disabled={copy}>
          <SelectTrigger className="w-32" aria-label="Format">
            {copy ? <span className="truncate">Same as source</span> : <SelectValue />}
          </SelectTrigger>
          <SelectContent>
            {FORMATS.map((f) => (
              <SelectItem key={f.value} value={f.value} disabled={!!unavailable.get(f.value)} description={unavailable.get(f.value) ? NOT_IN_BUILD : undefined}>
                {f.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Select
          value={customSize ? "custom" : prefs.resolution}
          onValueChange={(v) => onPrefs({ ...prefs, resolution: v, width: null, height: null })}
          disabled={copy || audioOnly}
        >
          <SelectTrigger className="w-24" aria-label="Resolution">
            {customSize ? <span className="truncate tabular">{`${prefs.width ?? "auto"}×${prefs.height ?? "auto"}`}</span> : <SelectValue />}
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="auto">Auto</SelectItem>
            <SelectItem value="source">Source</SelectItem>
            {RESOLUTIONS.map((r) => (
              <SelectItem key={r} value={r} disabled={srcShort > 0 && Number(r) > srcShort}>
                {r}p
              </SelectItem>
            ))}
            {customSize && <SelectItem value="custom">Custom</SelectItem>}
          </SelectContent>
        </Select>
        <Select value={customFps ? "custom" : prefs.fps} onValueChange={(v) => onPrefs({ ...prefs, fps: v })} disabled={copy || audioOnly}>
          <SelectTrigger className="w-24" aria-label="Frame rate">
            {customFps ? <span className="truncate tabular">{prefs.fps} fps</span> : <SelectValue />}
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="auto">Auto fps</SelectItem>
            <SelectItem value="source">Source fps</SelectItem>
            {FRAME_RATES.map((f) => (
              <SelectItem key={f} value={f} disabled={!!video && Number(f) > Math.round(video.fps)}>
                {f} fps
              </SelectItem>
            ))}
            {customFps && <SelectItem value="custom">{prefs.fps} fps</SelectItem>}
          </SelectContent>
        </Select>
        <AudioTracksMenu className="w-32" tracks={tracks} value={ticked} onChange={setTicked} disabled={gif} />
        <Tooltip label="Export settings">
          <Button variant="ghost" size="icon" aria-label="Export settings" onClick={() => setDialog(true)}>
            <SlidersHorizontal />
          </Button>
        </Tooltip>
      </div>
      {job ? (
        <ProgressRow job={job} onCancel={() => void api.cancelExport(job.id)} />
      ) : (
        <div className="flex min-h-7 min-w-0 flex-wrap items-center gap-x-3 gap-y-2">
          <div className="min-w-0 flex-1 basis-48 truncate text-xs text-fg-muted" title={summary}>
            {failure ? (
              <span className="text-danger" data-selectable>
                {failure}
              </span>
            ) : preview?.error ? (
              <span className="text-warning">{preview.error}</span>
            ) : (
              <span className="text-fg tabular">{summary}</span>
            )}
          </div>
          {!failure && !preview?.error && s?.copyFits && !copy && (
            <Tooltip label={`Export the selection as is, ${formatMB(s.copyBytes ?? 0)}. Starts at the keyframe before the in point.`}>
              <Button variant="ghost" size="sm" className="shrink-0 text-accent hover:text-accent" onClick={() => void start({ kind: "copy" })}>
                No re-encode
              </Button>
            </Tooltip>
          )}
          <div className="ml-auto flex shrink-0 items-center">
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
            <Tooltip label={exportDir}>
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
      <ExportDialog
        open={dialog}
        onOpenChange={setDialog}
        prefs={prefs}
        onPrefs={onPrefs}
        probe={probe}
        tools={tools}
        preview={preview}
        tracks={ticked}
        onTracks={setTicked}
        name={name}
        onName={setName}
        ext={ext}
        exportDir={exportDir}
        outputDir={outputDir}
        onExportDir={onExportDir}
      />
    </div>
  );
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
          {result.copied ? " · copied" : ""}
          {o.retries > 0 ? ` · ${o.retries + 1} encodes` : ""}
        </span>
      </div>
      <div className="flex shrink-0 items-center gap-1">
        <Button size="sm" variant="secondary" onClick={act(() => api.copyFile(o.output), "Copied to clipboard")}>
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
