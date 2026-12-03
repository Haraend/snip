import { listen } from "@tauri-apps/api/event";
import { CircleCheck, Clipboard, ExternalLink, FolderOpen, Gauge, Film, Monitor, SlidersHorizontal, Target, X } from "lucide-react";
import { type Ref, useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { toast } from "sonner";
import { AspectCustom, AspectSelect } from "@/components/aspect-controls";
import { AudioTracksMenu } from "@/components/audio-tracks";
import { ExportDialog } from "@/components/export-dialog";
import { ReelStrip } from "@/components/reel-strip";
import { TransitionMenu } from "@/components/transition-menu";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Kbd } from "@/components/ui/misc";
import { Progress } from "@/components/ui/progress";
import { Select, SelectContent, SelectItem, SelectSeparator, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Segmented } from "@/components/ui/tabs";
import { Tooltip, Why } from "@/components/ui/tooltip";
import {
  api, type ClipEntry, errorText, type ExportEvent, type FileFailure, type ExportOptions, type ExportPrefs, type ExportProgress, type Format, fileUrl, type Goal,
  type MediaInfo, type Outcome, type PlanPreview, type SizePreset, type ToolsStatus,
} from "@/lib/api";
import { FRAME_DEFAULT, type Frame, nudgeFrame, zoomFrame } from "@/lib/frame";
import { allTracks, ASPECTS, BUILTIN_PRESETS, cycleAspect, cycleStyle, effectCount, effectiveEffects, effectiveTransition, exportOptions, FORMATS, filesOptions, isAudioFormat, isLossless, LOSSLESS, resolvedFps, resolvedResolution, summaryText, tickedCount, withAspect } from "@/lib/export-prefs";
import { COPY_WHY, exportWhy, frameWhy, NO_ASPECT, formatItemWhy, formatWhy, fpsItemWhy, mixedAnyway, NO_VIDEO, pictureWhy, resolutionItemWhy, separateWhy, tracksWhy } from "@/lib/reasons";
import { explainPiece, flatten, length as pieceLength, type Reel, toPieces, total as reelTotal } from "@/lib/reel";
import { activeOf, batchEstimate, combinePreviews, isAltered, type Segments, toRanges } from "@/lib/segments";
import { formatMB, formatTime } from "@/lib/time";
import { formatEta } from "@/lib/utils";

export interface ExportHandle {
  start(): void;
  /** Separate files <-> one file (several segments only). */
  toggleJoin(): void;
  /** Every file of the last export on the clipboard. */
  copyResult(): void;
  /** One output per file, each whole, with the current settings (one job). */
  startFiles(paths: string[]): void;
  /** Export as is, when the bar offers it. */
  copyExport(): void;
  openSettings(): void;
  openFolder(): void;
  cancel(): void;
  focusName(): void;
  openTracks(): void;
  /** Next (1) or previous (-1) aspect ratio preset. */
  cycleAspect(dir: 1 | -1): void;
  /** Aspect fill: crop <-> blur. */
  toggleFill(): void;
  /** Move the crop frame by a step of the room left (-1, 0, 1 on each axis). */
  nudgeFrame(dx: -1 | 0 | 1, dy: -1 | 0 | 1): void;
  /** Zoom the crop frame in (1) or out (-1). */
  zoomFrame(dir: 1 | -1): void;
  /** Centre the crop frame at zoom 1. */
  resetFrame(): void;
  /** Show or hide the crop frame on the player. */
  toggleFrame(): void;
  /** Several tracks: mixed into one <-> kept separate. */
  toggleAudioMode(): void;
  /** Export the reel. */
  startReel(): void;
  /** Next (1) or previous (-1) transition style. */
  cycleTransition(dir: 1 | -1): void;
}

type Mode = "separate" | "join";
const MODE_KEY = "snip.join";

function loadMode(): Mode {
  try {
    return localStorage.getItem(MODE_KEY) === "join" ? "join" : "separate";
  } catch {
    return "separate";
  }
}

const RESOLUTIONS = ["1440", "1080", "720", "480", "360"];
const FRAME_RATES = ["60", "30", "24", "15"];
/** Share of the room one nudge moves the crop frame, and how much one key press zooms. */
const FRAME_STEP = 0.02;
const ZOOM_STEP = 0.25;

function goalValue({ goal: g, ...s }: ExportPrefs, presets: SizePreset[]): string {
  if (isLossless({ goal: g, ...s })) return "lossless";
  if (g.kind === "size") return presets.some((p) => p.mb === g.mb) ? `size:${g.mb}` : "custom";
  if (g.kind === "quality") return `quality:${g.level}`;
  return g.kind;
}

type Job = { id: string; progress: ExportProgress | null };
type Result = { outcomes: Outcome[]; entry: ClipEntry | null; copied: boolean; failures: FileFailure[] };

export function ExportBar({
  ref,
  media,
  segments,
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
  reel,
  reelSegments,
  missing,
  onSelectPiece,
  onRemovePiece,
  onMovePiece,
  onClearReel,
  onToggleFrame,
}: {
  ref: Ref<ExportHandle>;
  media: MediaInfo | null;
  segments: Segments;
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
  reel: Reel;
  /** The current segments of each reel video, by path. */
  reelSegments: Record<string, Segments>;
  /** Source files of reel videos that no longer exist. */
  missing: string[];
  onSelectPiece: (i: number) => void;
  onRemovePiece: (i: number) => void;
  onMovePiece: (from: number, to: number) => void;
  onClearReel: () => void;
  /** Show or hide the crop frame on the player. */
  onToggleFrame: () => void;
}) {
  const [picked, setPicked] = useState<{ path: string | null; tracks: number[] }>({ path: null, tracks: [] });
  const [name, setName] = useState("");
  const [customMb, setCustomMb] = useState(prefs.goal.kind === "size" ? String(prefs.goal.mb) : "25");
  const [preview, setPreview] = useState<PlanPreview | null>(null);
  const [job, setJob] = useState<Job | null>(null);
  const [result, setResult] = useState<Result | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [dialog, setDialog] = useState(false);
  const [tracksOpen, setTracksOpen] = useState(false);
  const nameInput = useRef<HTMLInputElement>(null);
  const jobRef = useRef<string | null>(null);

  const [mode, setMode] = useState<Mode>(loadMode);
  const [batch, setBatch] = useState<PlanPreview[] | null>(null);
  const probe = media?.probe ?? null;
  const tracks = probe?.audio ?? [];
  // Every track is ticked until the user changes it for this file.
  const ticked = picked.path === media?.path ? picked.tracks : allTracks(probe);
  const setTicked = (t: number[]) => setPicked({ path: media?.path ?? null, tracks: t });
  const unavailable = useMemo(() => new Map((tools?.formats ?? []).map((f) => [f.format, f.unavailable])), [tools]);
  const multi = segments.list.length > 1;
  const joined = multi && mode === "join";
  const active = activeOf(segments);
  const chooseMode = useCallback((m: Mode) => {
    setMode(m);
    try {
      localStorage.setItem(MODE_KEY, m);
    } catch {
      /* storage unavailable */
    }
  }, []);

  // A new file: fresh name.
  useEffect(() => {
    setName(media?.defaultName ?? "");
    setFailure(null);
  }, [media?.path]);

  const copy = prefs.goal.kind === "copy";
  const caps = useMemo(() => ({ copy, tools }), [copy, tools]);
  const unavailableTransitions = tools?.unavailableTransitions ?? [];
  const blockedTransition = copy ? COPY_WHY : null;
  const live = effectiveEffects(prefs.effects, caps);
  const fxCount = effectCount(live);
  // Stream copy would drop what these change.
  const changesPicture = fxCount > 0 || live.aspect != null || segments.list.some(isAltered);
  const kind = !multi ? "single" : joined ? "join" : "separate";
  const buildOptions = useCallback(
    (p: ExportPrefs, c: { copy: boolean; tools: ToolsStatus | null }): ExportOptions =>
      exportOptions(kind, p, c, { start: active.start, end: active.end, audio: ticked, gpu }, active),
    // biome-ignore lint/correctness/useExhaustiveDependencies: `ticked` is derived from picked and media
    [kind, active, picked, media, gpu],
  );
  const options: ExportOptions | null = useMemo(() => (media ? buildOptions(prefs, caps) : null), [media, buildOptions, prefs, caps]);
  const path = media?.path ?? "";
  const ranges = useMemo(() => toRanges(segments), [segments]);
  const pieces = useMemo(() => ranges.map((r) => ({ input: path, ...r })), [ranges, path]);
  const segmentPieces = useMemo(() => segments.list.map((_, i) => ({ input: path, name: "", start: 0, end: 0, video: 0, segment: i, count: segments.list.length })), [segments.list, path]);
  // Live plan preview (debounced): one file, the join, or one plan per segment.
  useEffect(() => {
    if (!media || !options || !ready) {
      setPreview(null);
      setBatch(null);
      return;
    }
    let stale = false;
    const fail = (e: unknown) => !stale && setPreview({ summary: null, ext: null, command: null, error: explainPiece(errorText(e), segmentPieces, true) });
    const t = setTimeout(() => {
      if (multi && !joined) {
        api
          .planSegments(media.path, ranges, options)
          .then((list) => {
            if (stale) return;
            setBatch(list);
            setPreview(combinePreviews(list));
          })
          .catch(fail);
        return;
      }
      (joined ? api.planJoin(pieces, options) : api.planExport(media.path, options))
        .then((p) => {
          if (stale) return;
          setBatch(null);
          setPreview(p);
        })
        .catch(fail);
    }, 120);
    return () => {
      stale = true;
      clearTimeout(t);
    };
  }, [media, options, ready, multi, joined, pieces, ranges]);

  // ---------- the reel ----------

  const [reelPreview, setReelPreview] = useState<PlanPreview | null>(null);
  const reelCount = reel.list.length;
  // Every segment of every reel video, as it is right now.
  const flat = useMemo(() => flatten(reel, (p) => reelSegments[p]), [reel, reelSegments]);
  const reelPieces = useMemo(() => toPieces(flat), [flat]);
  const reelInfo = useMemo(() => {
    const info: Record<string, { count: number; length: number }> = {};
    for (const p of flat) info[p.input] = { count: p.count, length: (info[p.input]?.length ?? 0) + pieceLength(p) };
    return info;
  }, [flat]);
  const reelTotals = { videos: reel.list.length, segments: flat.length };
  const reelOptions: ExportOptions = useMemo(() => exportOptions("reel", prefs, caps, { start: 0, end: 0, audio: null, gpu }), [prefs, caps, gpu]);
  const reelEstimate = reelTotal(flat, effectiveTransition(prefs.transition, caps));
  const reelMissing = reel.list.find((x) => missing.includes(x.input));
  useEffect(() => {
    if (reelCount === 0 || !ready || reelMissing) {
      setReelPreview(null);
      return;
    }
    let stale = false;
    const t = setTimeout(() => {
      api
        .planJoin(reelPieces, reelOptions)
        .then((r) => !stale && setReelPreview(r))
        .catch((e) => !stale && setReelPreview({ summary: null, ext: null, command: null, error: errorText(e) }));
    }, 120);
    return () => {
      stale = true;
      clearTimeout(t);
    };
  }, [reelCount, ready, reelMissing, reelPieces, reelOptions]);
  const reelProblem = reelMissing ? `${reelMissing.name} not found` : reelPreview?.error ? explainPiece(reelPreview.error, flat) : null;
  const reelBusy = !ready ? "ffmpeg is not ready" : job ? "Export running" : !reelPreview?.summary && !reelProblem ? "Working out the plan" : null;
  const reelBlocked = !!reelBusy || !!reelProblem;
  const startReel = useCallback(async () => {
    if (reelBlocked) return;
    setFailure(null);
    setResult(null);
    try {
      const id = await api.startJoin(reelPieces, reelOptions, "reel");
      jobRef.current = id;
      setJob({ id, progress: null });
    } catch (e) {
      setFailure(errorText(e));
    }
  }, [reelBlocked, reelPieces, reelOptions]);

  useEffect(() => {
    const un = listen<ExportEvent>("export", async ({ payload: e }) => {
      if (e.id !== jobRef.current) return;
      if (e.state === "running") {
        setJob({ id: e.id, progress: e.progress ?? null });
        return;
      }
      jobRef.current = null;
      setJob(null);
      const outcomes = e.outcomes ?? [];
      const failures = e.failures ?? [];
      const first = outcomes[0];
      if (first || failures.length > 0) setResult({ outcomes, entry: null, copied: e.copied, failures });
      if (first) {
        onExported(first);
        if (outcomes.length === 1) {
          api.clipEntry(first.output).then((entry) => setResult((r) => (r?.outcomes[0]?.output === first.output ? { ...r, entry } : r))).catch(() => {});
        }
      }
      if (e.state === "done" && first) {
        const what = outcomes.length > 1 ? `${outcomes.length} files` : first.output;
        if (e.copied) toast.success(outcomes.length > 1 ? "Copied files to clipboard" : "Copied to clipboard", { description: what });
        else toast.success("Export finished", { description: what });
        for (const o of outcomes) if (o.note) toast.warning(o.note);
        if (failures.length > 0) toast.error(`${failures.length} failed`, { description: failures.map((f) => `${f.name}: ${f.message}`).join("\n") });
      } else if (e.state === "failed" && failures.length > 0) {
        toast.error(`${failures.length} failed`, { description: failures.map((f) => `${f.name}: ${f.message}`).join("\n") });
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
  const blockedWhy = blocked ? exportWhy({ media: !!media, ready, running: !!job, planning: !preview?.summary, error: preview?.error ?? null }) : null;
  const start = useCallback(
    async (goal?: Goal) => {
      if (blocked || !media || !options) return;
      setFailure(null);
      setResult(null);
      const o = goal ? buildOptions({ ...prefs, goal }, { copy: goal.kind === "copy", tools }) : options;
      const n = name || media.defaultName;
      try {
        const id = !multi
          ? await api.startExport(media.path, o, n)
          : joined
            ? await api.startJoin(pieces, o, n)
            : await api.startSegments(media.path, ranges, o, n);
        jobRef.current = id;
        setJob({ id, progress: null });
      } catch (e) {
        setFailure(errorText(e));
      }
    },
    [blocked, media, options, name, multi, joined, pieces, ranges, buildOptions, prefs, tools],
  );
  const startFiles = useCallback(
    async (paths: string[]) => {
      if (jobRef.current) {
        toast.error("An export is already running");
        return;
      }
      setFailure(null);
      setResult(null);
      try {
        const id = await api.startFiles(paths, filesOptions(prefs, caps, gpu));
        jobRef.current = id;
        setJob({ id, progress: null });
      } catch (e) {
        setFailure(errorText(e));
      }
    },
    [prefs, gpu, caps],
  );
  const openFolder = useCallback(() => void api.ensureDir(exportDir).then(() => api.openPath(exportDir)).catch((e) => toast.error(errorText(e))), [exportDir]);
  const resultRef = useRef(result);
  resultRef.current = result;
  const previewRef = useRef(preview);
  previewRef.current = preview;
  const frameAct = (to: (f: Frame) => Frame) => {
    const why = frameWhy({ copy, format: prefs.format, aspect: prefs.effects.aspect, fill: prefs.effects.fill });
    if (why) toast(why);
    else onPrefs({ ...prefs, effects: { ...prefs.effects, frame: to(prefs.effects.frame) } });
  };
  useImperativeHandle(
    ref,
    () => ({
      start: () => void start(),
      startFiles: (paths) => void startFiles(paths),
      copyExport: () => {
        const p = previewRef.current;
        if (p?.summary?.copyFits && prefs.goal.kind !== "copy" && !changesPicture) void start({ kind: "copy" });
      },
      openSettings: () => setDialog(true),
      openFolder,
      cancel: () => jobRef.current && void api.cancelExport(jobRef.current),
      focusName: () => {
        nameInput.current?.focus();
        nameInput.current?.select();
      },
      openTracks: () => setTracksOpen(true),
      cycleAspect: (dir) => {
        const why = pictureWhy(copy, prefs.format);
        if (why) toast(why);
        else onPrefs({ ...prefs, effects: withAspect(prefs.effects, cycleAspect(prefs.effects.aspect, dir)) });
      },
      toggleFill: () => {
        if (prefs.effects.aspect == null) toast(NO_ASPECT);
        else onPrefs({ ...prefs, effects: { ...prefs.effects, fill: prefs.effects.fill === "crop" ? "blur" : "crop" } });
      },
      nudgeFrame: (dx, dy) => frameAct((f) => nudgeFrame(f, dx * FRAME_STEP, dy * FRAME_STEP)),
      zoomFrame: (dir) => frameAct((f) => zoomFrame(f, dir * ZOOM_STEP)),
      resetFrame: () => frameAct(() => FRAME_DEFAULT),
      toggleFrame: () => {
        const why = frameWhy({ copy, format: prefs.format, aspect: prefs.effects.aspect, fill: prefs.effects.fill });
        if (why) toast(why);
        else onToggleFrame();
      },
      toggleAudioMode: () => {
        const why = tracksWhy(tracks.length, prefs.format === "gif") ?? (tickedCount(tracks.length, ticked) < 2 ? "Needs at least two tracks" : separateWhy(prefs.format));
        if (why) toast(why);
        else onPrefs({ ...prefs, audioMode: prefs.audioMode === "mix" ? "separate" : "mix" });
      },
      startReel: () => void startReel(),
      cycleTransition: (dir) => {
        if (reelCount > 0 || joined) onPrefs({ ...prefs, transition: { ...prefs.transition, style: cycleStyle(prefs.transition.style, dir, unavailableTransitions) } });
      },
      toggleJoin: () => multi && chooseMode(joined ? "separate" : "join"),
      copyResult: () => {
        const r = resultRef.current;
        if (!r) return;
        api
          .copyFiles(r.outcomes.map((o) => o.output))
          .then(() => toast.success(r.outcomes.length > 1 ? "Copied files to clipboard" : "Copied to clipboard"))
          .catch((e) => toast.error(errorText(e)));
      },
    }),
    // biome-ignore lint/correctness/useExhaustiveDependencies: previewRef is read at call time
    [start, startFiles, startReel, openFolder, multi, joined, chooseMode, onPrefs, prefs, onToggleFrame, reelCount, unavailableTransitions, copy, tracks.length, ticked],
  );

  const setGoal = (v: string) => {
    if (v === "copy") onPrefs({ ...prefs, goal: { kind: "copy" } });
    else if (v === "custom") {
      const mb = Number.parseFloat(customMb);
      onPrefs({ ...prefs, goal: { kind: "size", mb: mb > 0 ? mb : 25 } });
    } else if (v.startsWith("size:")) onPrefs({ ...prefs, goal: { kind: "size", mb: Number(v.slice(5)) } });
    else if (v === "lossless") onPrefs({ ...prefs, ...LOSSLESS, width: null, height: null });
    else if (v.startsWith("quality:")) onPrefs({ ...prefs, goal: { kind: "quality", level: v.slice(8) as "high" } });
  };
  const goal = goalValue(prefs, presets);
  const gif = prefs.format === "gif";
  const audioOnly = isAudioFormat(prefs.format);
  const video = probe?.video;
  const srcShort = video ? Math.min(video.width, video.height) : 0;
  const srcFps = video ? Math.round(video.fps) : 0;
  const s = preview?.summary;
  const noPicture = pictureWhy(copy, prefs.format);
  const aspect = prefs.effects.aspect;
  const nTicked = tickedCount(tracks.length, ticked);
  const mixNote = mixedAnyway(prefs.audioMode, nTicked, prefs.format, s);
  const resolvedRes = resolvedResolution(s);
  const resolvedRate = resolvedFps(s);
  const ext = preview?.ext ?? (copy ? "" : prefs.format === "webm-vp9" ? "webm" : gif ? "gif" : audioOnly ? prefs.format : "mp4");
  const customSize = prefs.width != null || prefs.height != null;
  const customFps = !["auto", "source", ...FRAME_RATES].includes(prefs.fps);
  const allPresets = [...BUILTIN_PRESETS, ...prefs.presets];
  const summary = summaryText(s, prefs.goal.kind, copy, gif, batch ? batchEstimate(batch) : undefined);
  const reelSummary = reelPreview?.summary ? `${summaryText(reelPreview.summary, prefs.goal.kind, copy, gif, null)} · ${formatTime(reelPreview.summary.length)}` : formatTime(reelEstimate);

  // The reel strip is drawn above the timeline, in a slot the player provides.
  const [reelSlot, setReelSlot] = useState<HTMLElement | null>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: look the slot up again when the strip appears
  useEffect(() => setReelSlot(document.getElementById("reel-slot")), [reel.list.length]);

  return (
    <div className="@container flex shrink-0 flex-col gap-2 border-t border-line px-3 py-2">
      {reel.list.length > 0 &&
        (reelSlot
          ? createPortal(
              <div className="border-t border-line px-3 py-2">
              <ReelStrip
                reel={reel}
                missing={missing}
                transition={prefs.transition}
                unavailable={unavailableTransitions}
                blocked={blockedTransition}
                onTransition={(t) => onPrefs({ ...prefs, transition: t })}
                summary={reelSummary}
                problem={reelProblem}
                busy={reelBusy}
                info={reelInfo}
                totals={reelTotals}
                onSelect={onSelectPiece}
                onRemove={onRemovePiece}
                onMove={onMovePiece}
                onClear={onClearReel}
                onExport={() => void startReel()}
              />
              </div>,
              reelSlot,
            )
          : (
          <ReelStrip
            reel={reel}
            missing={missing}
            transition={prefs.transition}
            unavailable={unavailableTransitions}
            blocked={blockedTransition}
            onTransition={(t) => onPrefs({ ...prefs, transition: t })}
            summary={reelSummary}
            problem={reelProblem}
            busy={reelBusy}
            info={reelInfo}
            totals={reelTotals}
            onSelect={onSelectPiece}
            onRemove={onRemovePiece}
            onMove={onMovePiece}
            onClear={onClearReel}
            onExport={() => void startReel()}
          />
            ))}
      {result && <ResultRow result={result} onDismiss={() => setResult(null)} />}
      <div className="flex flex-wrap items-center gap-1.5">
        {multi && (
          <Tooltip label={<>One file per segment, or all joined into one <Kbd>Ctrl</Kbd> <Kbd>J</Kbd></>}>
            <Segmented
              value={mode}
              onValueChange={chooseMode}
              options={[
                { value: "separate", label: "Split" },
                { value: "join", label: "Join" },
              ]}
            />
          </Tooltip>
        )}
        {joined && (
          <TransitionMenu
            value={prefs.transition}
            onChange={(t) => onPrefs({ ...prefs, transition: t })}
            unavailable={unavailableTransitions}
            blocked={blockedTransition}
            showScope={false}
            compact
          />
        )}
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
          <SelectTrigger compact className="w-auto min-w-28.5" icon={Target} aria-label="Goal">
            {prefs.goal.kind === "crf" && goal !== "lossless" ? (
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
            <SelectItem value="lossless">Visually lossless</SelectItem>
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
        <Why reason={formatWhy(copy)} className="w-27">
          <Select value={prefs.format} onValueChange={(v) => onPrefs({ ...prefs, format: v as Format, container: null })} disabled={copy}>
            <SelectTrigger compact icon={Film} aria-label="Format">
              {copy ? <span className="truncate">As source</span> : <SelectValue />}
            </SelectTrigger>
            <SelectContent>
              {FORMATS.map((f) => {
                const why = formatItemWhy(f.value, unavailable.get(f.value), joined);
                return (
                  <SelectItem key={f.value} value={f.value} disabled={!!why} reason={why}>
                    {f.label}
                  </SelectItem>
                );
              })}
            </SelectContent>
          </Select>
        </Why>
        <Why reason={noPicture} className="w-27.5">
          <Select
            value={customSize ? "custom" : prefs.resolution}
            onValueChange={(v) => onPrefs({ ...prefs, resolution: v, width: null, height: null })}
            disabled={!!noPicture}
          >
            <SelectTrigger compact icon={Monitor} aria-label="Resolution">
              <span className="truncate tabular">
                {customSize ? `${prefs.width ?? "auto"}×${prefs.height ?? "auto"}` : prefs.resolution === "auto" ? (resolvedRes ? `Auto · ${resolvedRes}` : "Auto") : prefs.resolution === "source" ? "Source" : `${prefs.resolution}p`}
              </span>
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="auto" description="Fits the goal">
                Auto
              </SelectItem>
              <SelectItem value="source">Source</SelectItem>
              {RESOLUTIONS.map((r) => {
                const why = resolutionItemWhy(r, srcShort);
                return (
                  <SelectItem key={r} value={r} disabled={!!why} reason={why}>
                    {r}p
                  </SelectItem>
                );
              })}
              {customSize && <SelectItem value="custom">Custom</SelectItem>}
            </SelectContent>
          </Select>
        </Why>
        <AspectSelect
          aspect={aspect}
          fill={prefs.effects.fill}
          onAspect={(a) => onPrefs({ ...prefs, effects: withAspect(prefs.effects, a) })}
          reason={noPicture}
          className="w-25"
          compact
        />
        {aspect != null && !noPicture && !ASPECTS.includes(aspect) && (
          <AspectCustom aspect={aspect} onAspect={(a) => onPrefs({ ...prefs, effects: withAspect(prefs.effects, a) })} reason={noPicture} />
        )}
        <Why reason={noPicture} className="w-28">
          <Select value={customFps ? "custom" : prefs.fps} onValueChange={(v) => onPrefs({ ...prefs, fps: v })} disabled={!!noPicture}>
            <SelectTrigger compact icon={Gauge} aria-label="Frame rate">
              <span className="truncate tabular">
                {customFps ? `${prefs.fps} fps` : prefs.fps === "auto" ? (resolvedRate ? `Auto · ${resolvedRate}` : "Auto") : prefs.fps === "source" ? "Source" : `${prefs.fps} fps`}
              </span>
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="auto" description="Fits the goal">
                Auto
              </SelectItem>
              <SelectItem value="source">Source</SelectItem>
              {FRAME_RATES.map((f) => {
                const why = fpsItemWhy(f, srcFps);
                return (
                  <SelectItem key={f} value={f} disabled={!!why} reason={why}>
                    {f} fps
                  </SelectItem>
                );
              })}
              {customFps && <SelectItem value="custom">{prefs.fps} fps</SelectItem>}
            </SelectContent>
          </Select>
        </Why>
        <AudioTracksMenu
          className="min-w-23"
          compact
          tracks={tracks}
          value={ticked}
          onChange={setTicked}
          mode={prefs.audioMode}
          shownMode={mixNote ? "mix" : prefs.audioMode}
          note={mixNote}
          onMode={(m) => onPrefs({ ...prefs, audioMode: m })}
          format={prefs.format}
          reason={tracksWhy(tracks.length, gif)}
          open={tracksOpen}
          onOpenChange={setTracksOpen}
        />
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
          {!failure && !preview?.error && s?.copyFits && !copy && !changesPicture && (
            <Tooltip label={<>{multi ? `Export the segments as is, ${formatMB(s.copyBytes ?? 0)} each at most. Each cut starts at the keyframe before its in point.` : `Export the selection as is, ${formatMB(s.copyBytes ?? 0)}. Starts at the keyframe before the in point.`} <Kbd>Ctrl</Kbd> <Kbd>Shift</Kbd> <Kbd>E</Kbd></>}>
              <Button variant="ghost" size="sm" className="shrink-0 text-accent hover:text-accent" onClick={() => void start({ kind: "copy" })}>
                No re-encode
              </Button>
            </Tooltip>
          )}
          <div className="ml-auto flex shrink-0 items-center">
            <Why reason={media ? null : NO_VIDEO}>
              <Input
                ref={nameInput}
                className="w-36 rounded-r-none @3xl:w-48"
                aria-label="File name"
                title="File name (F2)"
                value={name}
                placeholder={media?.defaultName ?? "File name"}
                disabled={!media}
                onChange={(e) => setName(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && void start()}
              />
            </Why>
            <span className="flex h-7 items-center rounded-r-md border border-l-0 border-line-strong bg-app px-2 text-xs text-fg-muted">
              {multi && !joined ? "-n" : ""}.{ext || "…"}
            </span>
            <Tooltip label={<>{exportDir} <Kbd>Ctrl</Kbd> <Kbd>Shift</Kbd> <Kbd>O</Kbd></>}>
              <Button variant="ghost" size="icon" aria-label="Open export folder" onClick={openFolder}>
                <FolderOpen />
              </Button>
            </Tooltip>
            <Tooltip label={<>Export settings{fxCount > 0 ? ` · ${fxCount} ${fxCount === 1 ? "effect" : "effects"}` : ""} <Kbd>Ctrl</Kbd> <Kbd>,</Kbd></>}>
              <Button variant="ghost" size="icon" className={fxCount > 0 ? "w-auto gap-1 px-2" : undefined} aria-label="Export settings" onClick={() => setDialog(true)}>
                <SlidersHorizontal />
                {fxCount > 0 && <span className="rounded-sm bg-accent-subtle px-1 text-2xs leading-4 font-semibold text-accent tabular">FX {fxCount}</span>}
              </Button>
            </Tooltip>
            <Tooltip label={blockedWhy ?? <>{reelCount > 0 ? "Export the open video" : "Export"} <Kbd>Ctrl</Kbd> <Kbd>E</Kbd></>}>
              <span tabIndex={blockedWhy ? 0 : undefined} className="ml-2 inline-flex rounded-md">
                <Button variant={reelCount > 0 ? "secondary" : "primary"} disabled={blocked} onClick={() => void start()}>
                  {reelCount > 0 ? "Export clip" : "Export"}
                </Button>
              </span>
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
        joined={joined}
        estimate={batch ? batchEstimate(batch) : undefined}
        tools={tools}
        preview={preview}
        tracks={ticked}
        onTracks={setTicked}
        mixNote={mixNote}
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
      {p && p.items > 1 && <span className="shrink-0 text-xs text-fg tabular">{`${p.item} / ${p.items}`}</span>}
      <Progress value={p ? p.percent : null} className="flex-1" />
      <span className="w-10 shrink-0 text-right text-xs text-fg tabular">{p ? `${Math.floor(p.percent * 100)}%` : ""}</span>
      <span className="hidden w-12 shrink-0 text-right text-xs text-fg-muted tabular @xl:inline">{p?.speed ? `${p.speed.toFixed(1)}×` : ""}</span>
      <span className="hidden w-16 shrink-0 text-right text-xs text-fg-muted tabular @xl:inline">{p?.eta != null ? formatEta(p.eta) : ""}</span>
      <Tooltip label={<>Cancel <Kbd>Ctrl</Kbd> <Kbd>Shift</Kbd> <Kbd>X</Kbd></>}>
        <Button variant="ghost" size="sm" onClick={onCancel}>
          Cancel
        </Button>
      </Tooltip>
    </div>
  );
}

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

function run(f: () => Promise<void>, ok?: string) {
  return () => {
    f()
      .then(() => ok && toast.success(ok))
      .catch((e) => toast.error(errorText(e)));
  };
}

function FileActions({ output }: { output: string }) {
  return (
    <>
      <Tooltip label="Copy file">
        <Button size="icon-sm" variant="ghost" aria-label="Copy file" onClick={run(() => api.copyFile(output), "Copied to clipboard")}>
          <Clipboard />
        </Button>
      </Tooltip>
      <Tooltip label="Show in folder">
        <Button size="icon-sm" variant="ghost" aria-label="Show in folder" onClick={run(() => api.reveal(output))}>
          <FolderOpen />
        </Button>
      </Tooltip>
      <Tooltip label="Open">
        <Button size="icon-sm" variant="ghost" aria-label="Open" onClick={run(() => api.openPath(output))}>
          <ExternalLink />
        </Button>
      </Tooltip>
    </>
  );
}

function ResultRow({ result, onDismiss }: { result: Result; onDismiss: () => void }) {
  const { outcomes } = result;
  if (outcomes.length > 1 || result.failures.length > 0) return <ResultList result={result} onDismiss={onDismiss} />;
  const o = outcomes[0];
  const name = fileName(o.output);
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
        <Tooltip label={<>Copy file <Kbd>Ctrl</Kbd> <Kbd>Shift</Kbd> <Kbd>C</Kbd></>}>
          <Button size="sm" variant="secondary" onClick={run(() => api.copyFile(o.output), "Copied to clipboard")}>
            <Clipboard />
            <span className="hidden @lg:inline">Copy file</span>
          </Button>
        </Tooltip>
        <Tooltip label="Show in folder">
          <Button size="icon-sm" variant="ghost" aria-label="Show in folder" onClick={run(() => api.reveal(o.output))}>
            <FolderOpen />
          </Button>
        </Tooltip>
        <Tooltip label="Open">
          <Button size="icon-sm" variant="ghost" aria-label="Open" onClick={run(() => api.openPath(o.output))}>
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

/** Several outputs: one row each under a header with Copy all. */
function ResultList({ result, onDismiss }: { result: Result; onDismiss: () => void }) {
  const { outcomes } = result;
  const total = outcomes.reduce((n, o) => n + o.size, 0);
  const { failures } = result;
  return (
    <div className="flex min-w-0 flex-col rounded-md border border-line bg-raised">
      <div className="flex h-8 min-w-0 items-center gap-2 border-b border-line px-2">
        <CircleCheck className="size-3.5 shrink-0 text-success" />
        <span className="min-w-0 flex-1 truncate text-sm text-fg tabular">
          {outcomes.length > 0 && `${outcomes.length} ${outcomes.length === 1 ? "file" : "files"} · ${formatMB(total)}`}
          {result.copied ? " · copied" : ""}
          {failures.length > 0 && <span className="text-danger">{outcomes.length > 0 ? " · " : ""}{failures.length} failed</span>}
        </span>
        {outcomes.length > 0 && (
          <Tooltip label={<>Copy all <Kbd>Ctrl</Kbd> <Kbd>Shift</Kbd> <Kbd>C</Kbd></>}>
            <Button size="sm" variant="secondary" onClick={run(() => api.copyFiles(outcomes.map((o) => o.output)), "Copied files to clipboard")}>
              <Clipboard />
              Copy all
            </Button>
          </Tooltip>
        )}
        <Tooltip label="Dismiss">
          <Button size="icon-sm" variant="ghost" aria-label="Dismiss" onClick={onDismiss}>
            <X />
          </Button>
        </Tooltip>
      </div>
      <div className="hidden max-h-16 flex-col divide-y divide-line overflow-y-auto [@media(min-height:600px)]:flex">
        {outcomes.map((o) => (
          <div key={o.output} className="flex h-8 shrink-0 min-w-0 items-center gap-2 px-2">
            <span className="min-w-0 flex-1 truncate text-xs text-fg" title={o.output}>
              {fileName(o.output)}
            </span>
            <span className="shrink-0 text-2xs text-fg-muted tabular">
              {formatMB(o.size)} · {formatTime(o.length)}
            </span>
            <FileActions output={o.output} />
          </div>
        ))}
        {failures.map((f) => (
          <div key={f.name} className="flex h-8 shrink-0 min-w-0 items-center gap-2 px-2" title={`${f.name}: ${f.message}`}>
            <span className="min-w-0 shrink-0 max-w-1/2 truncate text-xs text-fg">{f.name}</span>
            <span className="min-w-0 flex-1 truncate text-2xs text-danger">{f.message}</span>
          </div>
        ))}
      </div>
    </div>
  );
}
