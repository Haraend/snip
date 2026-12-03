import { open as pickFolder } from "@tauri-apps/plugin-dialog";
import { Copy, Film, FolderOpen, Gauge, Link2, Monitor, Trash2, Unlink2 } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { toast } from "sonner";
import { AspectCustom, AspectSelect, FillSegmented, FrameControls } from "@/components/aspect-controls";
import { MODE_LABEL } from "@/components/audio-tracks";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Dialog, DialogBody, DialogClose, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Slider } from "@/components/ui/slider";
import { Switch } from "@/components/ui/switch";
import { Segmented, Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Why } from "@/components/ui/tooltip";
import { api, type AudioCodec, type AudioMode, type Channels, type Container, type Effects, errorText, type ExportPrefs, type Format, type PlanPreview, type Probe, type ToolsStatus } from "@/lib/api";
import {
  ASPECTS, BUILTIN_PRESETS, CONTAINER_LABEL, containersFor, containerTakes, even, FORMATS, framedSize, isAudioFormat, NOT_IN_BUILD, outputFrame, sameSettings, settingsOf, summaryText, tickedCount, trackLabel, withAspect,
} from "@/lib/export-prefs";
import { AUDIO_ONLY, audioReasons, COPY_WHY, WHEN_JOINING, frameWhy, NO_ASPECT, formatItemWhy, fpsItemWhy, pictureWhy, resolutionItemWhy, separateWhy, tracksWhy, videoCodecWhy } from "@/lib/reasons";

const HW_NAMES: Record<string, string> = { nvenc: "NVIDIA", amf: "AMD", qsv: "Intel Quick Sync", videotoolbox: "VideoToolbox" };
const SOFTWARE: Record<string, string> = { "mp4-h264": "libx264", "mp4-h265": "libx265", "mp4-av1": "libsvtav1", "webm-vp9": "libvpx-vp9" };
const RESOLUTIONS = ["1440", "1080", "720", "480", "360"];
const FRAME_RATES = ["60", "30", "24", "15"];
const AUDIO_KBPS = [64, 96, 128, 160, 192, 256, 320];
const LEVEL_CRF = { high: 20, medium: 23, low: 28 };

function Row({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <div className="flex items-start gap-4 py-2">
      <div className="flex h-7 w-32 shrink-0 items-center text-xs text-fg-muted">{label}</div>
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        {children}
        {hint && <div className="truncate text-2xs text-fg-faint">{hint}</div>}
      </div>
    </div>
  );
}

/** Seconds, 0 or empty is off. Applied on Enter or when the field loses focus. */
function SecondsInput({ value, onChange, disabled, label }: { value: number; onChange: (v: number) => void; disabled: boolean; label: string }) {
  const [text, setText] = useState(value > 0 ? String(value) : "");
  useEffect(() => setText(value > 0 ? String(value) : ""), [value]);
  const commit = (v: string) => {
    const n = Number.parseFloat(v.replace(",", "."));
    if (v.trim() === "") onChange(0);
    else if (n >= 0 && n <= 30) onChange(Math.round(n * 100) / 100);
    else setText(value > 0 ? String(value) : "");
  };
  return (
    <div className="flex items-center gap-2">
      <Input
        className="w-24 tabular"
        inputMode="decimal"
        aria-label={label}
        placeholder="Off"
        disabled={disabled}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onBlur={(e) => commit(e.target.value)}
        onKeyDown={(e) => e.key === "Enter" && commit(e.currentTarget.value)}
      />
      <span className="text-xs text-fg-muted">s</span>
    </div>
  );
}

function NumberInput({ value, onChange, placeholder, className, ...rest }: { value: number | null; onChange: (v: number | null) => void; placeholder?: string; className?: string } & Omit<React.ComponentProps<"input">, "value" | "onChange">) {
  return (
    <Input
      className={`tabular ${className ?? ""}`}
      inputMode="numeric"
      placeholder={placeholder}
      value={value ?? ""}
      onChange={(e) => {
        const n = Number.parseInt(e.target.value.replace(/\D/g, ""), 10);
        onChange(Number.isFinite(n) && n > 0 ? n : null);
      }}
      {...rest}
    />
  );
}

export function ExportDialog({
  open,
  onOpenChange,
  prefs,
  onPrefs,
  probe,
  joined,
  estimate,
  tools,
  preview,
  tracks,
  onTracks,
  mixNote,
  name,
  onName,
  ext,
  exportDir,
  outputDir,
  onExportDir,
}: {
  open: boolean;
  onOpenChange: (v: boolean) => void;
  prefs: ExportPrefs;
  onPrefs: (p: ExportPrefs) => void;
  probe: Probe | null;
  /** Several segments go into one file. */
  joined: boolean;
  /** Size line for a job of several files, in place of the one file estimate. */
  estimate?: string | null;
  tools: ToolsStatus | null;
  preview: PlanPreview | null;
  tracks: number[];
  onTracks: (t: number[]) => void;
  /** Why "separate" comes out as one track, when the plan says so. */
  mixNote: string | null;
  name: string;
  onName: (n: string) => void;
  ext: string;
  exportDir: string;
  outputDir: string | null;
  onExportDir: (dir: string | null) => void;
}) {
  const [locked, setLocked] = useState(true);
  const noFx = tools?.unavailableEffects ?? [];
  // Why an effect cannot be set: stream copy, a picture effect on audio, or this ffmpeg build.
  const fxWhy = (key: keyof Effects, picture: boolean): string | undefined =>
    copy ? COPY_WHY : noFx.includes(key) ? NOT_IN_BUILD : picture && isAudioFormat(prefs.format) ? AUDIO_ONLY : undefined;
  const fx = (patch: Partial<Effects>) => set({ effects: { ...prefs.effects, ...patch } });
  const [presetName, setPresetName] = useState("");
  const set = (patch: Partial<ExportPrefs>) => onPrefs({ ...prefs, ...patch });
  const s = preview?.summary;
  const g = prefs.goal;
  const copy = g.kind === "copy";
  const gif = prefs.format === "gif";
  const audioFormat = isAudioFormat(prefs.format);
  const fmt = FORMATS.find((f) => f.value === prefs.format);
  const unavailable = new Map((tools?.formats ?? []).map((f) => [f.format, f.unavailable]));
  const video = probe?.video ?? null;
  const audioTracks = probe?.audio ?? [];
  const framed = framedSize(probe, prefs);
  const frame = outputFrame(probe, prefs);
  const aspect = prefs.effects.aspect;
  const noPictureWhy = pictureWhy(copy, prefs.format);
  const noCodecWhy = videoCodecWhy(copy, prefs.format);
  const noPicture = !!noPictureWhy;
  const noVideoCodec = !!noCodecWhy;
  const nTicked = tickedCount(audioTracks.length, tracks);
  const several = nTicked >= 2;
  const noSeparate = separateWhy(prefs.format);
  const trackReason = tracksWhy(audioTracks.length, gif);
  const audio = audioReasons({ gif, sourceTracks: audioTracks.length, ticked: nTicked, copy, format: prefs.format, audioCodec: prefs.audioCodec });
  const mode = g.kind === "size" ? "size" : g.kind === "bitrate" ? "bitrate" : g.kind === "copy" ? "copy" : "quality";
  const crf = g.kind === "crf" ? g.value : g.kind === "quality" ? LEVEL_CRF[g.level] : 23;
  const cpu = (s?.encoder ?? "CPU") === "CPU";
  const passReason = copy
    ? COPY_WHY
    : !fmt?.codec
      ? `${fmt?.label ?? "This format"} has no video encoder`
      : fmt.codec === "av1"
        ? "AV1 encodes in one pass"
        : mode === "quality"
          ? "Constant quality is one pass"
          : !cpu
            ? "GPU encoders are one pass"
            : null;

  const setMode = (m: string) => {
    if (m === "size") set({ goal: { kind: "size", mb: 10 } });
    else if (m === "quality") set({ goal: { kind: "crf", value: crf } });
    else if (m === "bitrate") set({ goal: { kind: "bitrate", kbps: s?.videoKbps ?? 2500 } });
    else set({ goal: { kind: "copy" } });
  };

  const hwPrefix = fmt?.codec === "h264" ? "h264_" : fmt?.codec === "h265" ? "hevc_" : null;
  const hw = hwPrefix ? (tools?.hardware ?? []).filter((e) => e.startsWith(hwPrefix)) : [];
  const hwLabel = (e: string) => HW_NAMES[e.split("_").pop() ?? ""] ?? e;

  const setWidth = (w: number | null) => {
    if (w == null) return set({ width: null, height: locked ? null : prefs.height, resolution: "auto" });
    set({ width: w, height: locked && frame ? even((w * frame.h) / frame.w) : prefs.height });
  };
  const setHeight = (h: number | null) => {
    if (h == null) return set({ height: null, width: locked ? null : prefs.width, resolution: "auto" });
    set({ height: h, width: locked && frame ? even((h * frame.w) / frame.h) : prefs.width });
  };
  const customSize = prefs.width != null || prefs.height != null;
  const srcShort = frame ? Math.min(frame.w, frame.h) : 0;
  const srcFps = video ? Math.round(video.fps) : 0;
  const customFps = !["auto", "source", ...FRAME_RATES].includes(prefs.fps);

  const containers = containersFor(prefs.format);
  const defaultContainer = containers[0];
  const container: Container | null = prefs.container ?? defaultContainer ?? null;
  const filtered = tracks.length > 1 || prefs.gainDb !== 0 || prefs.normalize || prefs.channels !== "auto";

  const all = [...BUILTIN_PRESETS, ...prefs.presets];
  const savePreset = () => {
    const n = presetName.trim();
    if (!n) return;
    const next = { name: n, settings: settingsOf(prefs) };
    set({ presets: [...prefs.presets.filter((p) => p.name !== n), next] });
    setPresetName("");
  };

  const cropOf = prefs.crop ?? { left: 0, top: 0, right: 0, bottom: 0 };
  const setCrop = (k: "left" | "top" | "right" | "bottom", v: number | null) => {
    const next = { ...cropOf, [k]: v ?? 0 };
    set({ crop: next.left + next.top + next.right + next.bottom === 0 ? null : next });
  };

  const copyCommand = () => {
    if (!preview?.command) return;
    navigator.clipboard
      .writeText(preview.command)
      .then(() => toast.success("Copied to clipboard"))
      .catch((e) => toast.error(errorText(e)));
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="h-140 max-w-xl" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>Export settings</DialogTitle>
        </DialogHeader>
        <Tabs defaultValue="video" className="flex min-h-0 flex-1 flex-col px-4 pt-2">
          <TabsList>
            <TabsTrigger value="video">Video</TabsTrigger>
            <TabsTrigger value="audio">Audio</TabsTrigger>
            <TabsTrigger value="effects">Effects</TabsTrigger>
            <TabsTrigger value="output">Output</TabsTrigger>
            <TabsTrigger value="presets">Presets</TabsTrigger>
          </TabsList>
          <DialogBody className="py-2 pr-3 pl-0">
            <TabsContent value="video" className="flex flex-col divide-y divide-line outline-none">
              <Row label="Codec">
                <Select value={prefs.format} onValueChange={(v) => set({ format: v as Format, container: null })}>
                  <SelectTrigger icon={Film}>
                    <SelectValue />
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
              </Row>
              <Row label="Encoder" hint={noCodecWhy ?? (hw.length === 0 ? "No GPU encoder for this codec" : s ? `Using ${s.encoder}` : undefined)}>
                <Why reason={noCodecWhy}>
                <Select value={prefs.encoder} onValueChange={(v) => set({ encoder: v })} disabled={noVideoCodec}>
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="auto">Auto</SelectItem>
                    {hw.map((e) => (
                      <SelectItem key={e} value={e}>
                        {hwLabel(e)} · {e}
                      </SelectItem>
                    ))}
                    <SelectItem value="cpu">CPU · {SOFTWARE[prefs.format] ?? "software"}</SelectItem>
                  </SelectContent>
                </Select>
                </Why>
              </Row>
              <Row label="Rate control" hint={audioFormat ? AUDIO_ONLY : undefined}>
                <Segmented
                  value={mode}
                  onValueChange={setMode}
                  options={[
                    { value: "size", label: "Target size" },
                    { value: "quality", label: "Quality", disabled: audioFormat, why: AUDIO_ONLY },
                    { value: "bitrate", label: "Bitrate" },
                    { value: "copy", label: "Stream copy" },
                  ]}
                />
                {mode === "size" && g.kind === "size" && (
                  <div className="flex items-center gap-2">
                    <Input
                      className="w-24 tabular"
                      inputMode="decimal"
                      aria-label="Size in MB"
                      defaultValue={g.mb}
                      key={g.mb}
                      onChange={(e) => {
                        const mb = Number.parseFloat(e.target.value);
                        if (mb > 0) set({ goal: { kind: "size", mb } });
                      }}
                    />
                    <span className="text-xs text-fg-muted">MB</span>
                  </div>
                )}
                {mode === "quality" && (
                  <div className="flex h-7 items-center gap-3">
                    <Slider min={10} max={45} step={1} value={[crf]} onValueChange={([v]) => set({ goal: { kind: "crf", value: v } })} />
                    <span className="w-16 shrink-0 text-right text-xs text-fg tabular">CRF {crf}</span>
                  </div>
                )}
                {mode === "bitrate" && g.kind === "bitrate" && (
                  <div className="flex items-center gap-2">
                    <NumberInput className="w-24" aria-label="Bitrate in kbps" value={g.kbps} onChange={(v) => set({ goal: { kind: "bitrate", kbps: v ?? 1 } })} />
                    <span className="text-xs text-fg-muted">kbps</span>
                  </div>
                )}
              </Row>
              <Row label="Speed" hint={noCodecWhy}>
                <Why reason={noCodecWhy}>
                  <Segmented
                    value={prefs.speed}
                    onValueChange={(v) => set({ speed: v })}
                    disabled={noVideoCodec}
                    className="w-full"
                    options={[
                      { value: "fastest", label: "Fastest" },
                      { value: "balanced", label: "Balanced" },
                      { value: "smallest", label: "Smallest" },
                    ]}
                  />
                </Why>
              </Row>
              <Row label="Passes" hint={passReason}>
                <Why reason={passReason}>
                  <Segmented
                    value={passReason ? "1" : String(prefs.passes)}
                    onValueChange={(v) => set({ passes: v === "2" ? 2 : 1 })}
                    disabled={!!passReason}
                    className="w-full"
                    options={[
                      { value: "1", label: "1 pass" },
                      { value: "2", label: "2 passes" },
                    ]}
                  />
                </Why>
              </Row>
              <Row label="Resolution" hint={noPictureWhy ?? (frame ? `Frame ${frame.w}×${frame.h}` : undefined)}>
                <div className="flex items-center gap-2">
                <Why reason={noPictureWhy} className="w-32 shrink-0">
                <Select
                  value={customSize ? "custom" : prefs.resolution}
                  onValueChange={(v) => set({ resolution: v, width: null, height: null })}
                  disabled={noPicture}
                >
                  <SelectTrigger icon={Monitor}>
                    <SelectValue />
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
                  <Why reason={noPictureWhy} className="w-20 shrink-0">
                    <NumberInput aria-label="Width" placeholder="Width" disabled={noPicture} value={prefs.width} onChange={setWidth} onBlur={() => prefs.width && set({ width: even(prefs.width) })} />
                  </Why>
                  <span className="text-xs text-fg-faint">×</span>
                  <Why reason={noPictureWhy ?? (gif ? "GIF is sized by its width" : null)} className="w-20 shrink-0">
                    <NumberInput aria-label="Height" placeholder="Height" disabled={noPicture || gif} value={prefs.height} onChange={setHeight} onBlur={() => prefs.height && set({ height: even(prefs.height) })} />
                  </Why>
                  <Why reason={noPictureWhy ?? (gif ? "GIF is sized by its width" : null)}>
                    <Button variant="ghost" size="icon" aria-label={locked ? "Unlock aspect ratio" : "Lock aspect ratio"} aria-pressed={locked} disabled={noPicture || gif} onClick={() => setLocked(!locked)}>
                      {locked ? <Link2 /> : <Unlink2 />}
                    </Button>
                  </Why>
                </div>
              </Row>
              <Row label="Frame rate" hint={noPictureWhy ?? (video ? `Source ${Math.round(video.fps * 100) / 100} fps` : undefined)}>
                <div className="flex items-center gap-2">
                <Why reason={noPictureWhy} className="w-32 shrink-0">
                <Select value={customFps ? "custom" : prefs.fps} onValueChange={(v) => set({ fps: v })} disabled={noPicture}>
                  <SelectTrigger icon={Gauge}>
                    <SelectValue />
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
                  <Why reason={noPictureWhy} className="w-20 shrink-0">
                    <NumberInput
                      aria-label="Custom frame rate"
                      placeholder="Custom"
                      disabled={noPicture}
                      value={customFps ? Number(prefs.fps) : null}
                      onChange={(v) => set({ fps: v == null ? "auto" : String(srcFps > 0 ? Math.min(v, srcFps) : v) })}
                    />
                  </Why>
                  <span className="text-xs text-fg-muted">fps</span>
                </div>
              </Row>
              <Row label="Rotate" hint={noCodecWhy}>
                <Why reason={noCodecWhy}>
                  <Segmented
                    value={String(prefs.rotate)}
                    onValueChange={(v) => set({ rotate: Number(v) as 0 })}
                    disabled={noVideoCodec}
                    className="w-full"
                    options={["0", "90", "180", "270"].map((r) => ({ value: r, label: `${r}°` }))}
                  />
                </Why>
              </Row>
              <Row label="Flip" hint={noCodecWhy}>
                <Why reason={noCodecWhy} className="self-start">
                  <div className="flex h-7 items-center gap-4 text-xs text-fg">
                    <label className="flex items-center gap-2">
                      <Checkbox checked={prefs.flipH} disabled={noVideoCodec} onCheckedChange={(v) => set({ flipH: v === true })} />
                      Horizontal
                    </label>
                    <label className="flex items-center gap-2">
                      <Checkbox checked={prefs.flipV} disabled={noVideoCodec} onCheckedChange={(v) => set({ flipV: v === true })} />
                      Vertical
                    </label>
                  </div>
                </Why>
              </Row>
              <Row label="Crop" hint={noCodecWhy ?? (prefs.crop && framed ? `Result ${framed.w}×${framed.h}` : "Pixels from each edge")}>
                <Why reason={noCodecWhy} className="self-start">
                  <div className="flex items-center gap-2">
                    {(["left", "top", "right", "bottom"] as const).map((k) => (
                      <NumberInput key={k} className="w-16" aria-label={`Crop ${k}`} placeholder={k[0].toUpperCase() + k.slice(1)} disabled={noVideoCodec} value={prefs.crop?.[k] || null} onChange={(v) => setCrop(k, v)} />
                    ))}
                  </div>
                </Why>
              </Row>
              <Row label="Aspect ratio" hint={noPictureWhy ?? (noFx.includes("aspect") ? NOT_IN_BUILD : aspect && frame ? `Result ${frame.w}×${frame.h}` : aspect == null ? NO_ASPECT : undefined)}>
                <div className="flex items-center gap-2">
                  <AspectSelect aspect={aspect} fill={prefs.effects.fill} onAspect={(a) => set({ effects: withAspect(prefs.effects, a) })} reason={noPictureWhy ?? (noFx.includes("aspect") ? NOT_IN_BUILD : null)} className="w-32 shrink-0" />
                  {aspect != null && !ASPECTS.includes(aspect) && <AspectCustom aspect={aspect} onAspect={(a) => set({ effects: withAspect(prefs.effects, a) })} reason={noPictureWhy} />}
                  <FillSegmented fill={prefs.effects.fill} onFill={(v) => fx({ fill: v })} reason={noPictureWhy ?? (noFx.includes("aspect") ? NOT_IN_BUILD : aspect == null ? NO_ASPECT : null)} />
                </div>
                {aspect != null && <FrameControls frame={prefs.effects.frame} onFrame={(f) => fx({ frame: f })} reason={frameWhy({ copy, format: prefs.format, aspect, fill: prefs.effects.fill })} />}
              </Row>
            </TabsContent>

            <TabsContent value="audio" className="flex flex-col divide-y divide-line outline-none">
              <Row label="Tracks" hint={trackReason ?? (several ? (mixNote ?? noSeparate) : undefined)}>
                {audioTracks.length > 0 && (
                  <Why reason={trackReason} className="self-start">
                    <div className="flex min-w-0 flex-col">
                      {audioTracks.length > 1 && (
                        <label className="flex h-7 min-w-0 items-center gap-2 text-xs text-fg-muted">
                          <Checkbox checked={nTicked === audioTracks.length} disabled={!!trackReason} onCheckedChange={(on) => onTracks(on === true ? audioTracks.map((_, i) => i) : [])} />
                          All tracks
                        </label>
                      )}
                      {audioTracks.map((t, i) => (
                        // biome-ignore lint/suspicious/noArrayIndexKey: tracks are positional
                        <label key={i} className="flex h-7 min-w-0 items-center gap-2 text-xs text-fg">
                          <Checkbox
                            checked={tracks.includes(i)}
                            disabled={!!trackReason}
                            onCheckedChange={(on) => onTracks(on === true ? [...tracks, i].sort((a, b) => a - b) : tracks.filter((x) => x !== i))}
                          />
                          <span className="truncate">{trackLabel(t, i)}</span>
                        </label>
                      ))}
                    </div>
                  </Why>
                )}
                {several && !trackReason && (
                  <Segmented
                    value={prefs.audioMode}
                    onValueChange={(m: AudioMode) => set({ audioMode: m })}
                    className="self-start"
                    options={[
                      { value: "mix", label: MODE_LABEL.mix },
                      { value: "separate", label: MODE_LABEL.separate, disabled: !!noSeparate, why: noSeparate },
                    ]}
                  />
                )}
              </Row>
              <Row label="Codec" hint={audio.codec}>
                <Why reason={audio.codec}>
                <Select value={prefs.audioCodec} onValueChange={(v) => set({ audioCodec: v as AudioCodec })} disabled={!!audio.codec}>
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="auto">Auto</SelectItem>
                    {(["aac", "opus", "mp3"] as const).map((c) => (
                      <SelectItem key={c} value={c} disabled={!!container && !containerTakes(container, c)} reason={container && !containerTakes(container, c) ? `Not supported in ${CONTAINER_LABEL[container]}` : undefined}>
                        {{ aac: "AAC", opus: "Opus", mp3: "MP3" }[c]}
                      </SelectItem>
                    ))}
                    <SelectItem value="copy" disabled={filtered || joined} reason={joined ? WHEN_JOINING : filtered ? "Not available with filters or several tracks" : undefined}>
                      Copy
                    </SelectItem>
                  </SelectContent>
                </Select>
                </Why>
              </Row>
              <Row label="Bitrate" hint={audio.bitrate}>
                <Why reason={audio.bitrate}>
                <Select
                  value={prefs.audioKbps ? String(prefs.audioKbps) : "auto"}
                  onValueChange={(v) => set({ audioKbps: v === "auto" ? null : Number(v) })}
                  disabled={!!audio.bitrate}
                >
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="auto">Auto</SelectItem>
                    {AUDIO_KBPS.map((k) => (
                      <SelectItem key={k} value={String(k)}>
                        {k} kbps
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
                </Why>
              </Row>
              <Row label="Channels" hint={audio.filters}>
                <Why reason={audio.filters}>
                  <Segmented
                    value={prefs.channels}
                    onValueChange={(v: Channels) => set({ channels: v })}
                    disabled={!!audio.filters}
                    className="w-full"
                    options={[
                      { value: "auto", label: "Auto" },
                      { value: "stereo", label: "Stereo" },
                      { value: "mono", label: "Mono" },
                    ]}
                  />
                </Why>
              </Row>
              <Row label="Gain" hint={audio.filters}>
                <Why reason={audio.filters}>
                  <div className="flex h-7 min-w-0 flex-1 items-center gap-3">
                    <Slider min={-20} max={20} step={0.5} value={[prefs.gainDb]} disabled={!!audio.filters} onValueChange={([v]) => set({ gainDb: v })} />
                    <span className="w-16 shrink-0 text-right text-xs text-fg tabular">{prefs.gainDb > 0 ? "+" : ""}{prefs.gainDb} dB</span>
                  </div>
                </Why>
              </Row>
              <Row label="Normalise loudness" hint={audio.filters ?? "−16 LUFS"}>
                <Why reason={audio.filters} className="self-start">
                  <Switch checked={prefs.normalize} disabled={!!audio.filters} onCheckedChange={(v) => set({ normalize: v })} />
                </Why>
              </Row>
            </TabsContent>

            <TabsContent value="effects" className="flex flex-col divide-y divide-line outline-none">
              <Row label="Fade in" hint={fxWhy("fadeIn", false)}>
                <Why reason={fxWhy("fadeIn", false)} className="self-start"><SecondsInput label="Fade in seconds" value={prefs.effects.fadeIn} disabled={!!fxWhy("fadeIn", false)} onChange={(v) => fx({ fadeIn: v })} /></Why>
              </Row>
              <Row label="Fade out" hint={fxWhy("fadeOut", false)}>
                <Why reason={fxWhy("fadeOut", false)} className="self-start"><SecondsInput label="Fade out seconds" value={prefs.effects.fadeOut} disabled={!!fxWhy("fadeOut", false)} onChange={(v) => fx({ fadeOut: v })} /></Why>
              </Row>
              <Row label="Cinematic bars" hint={fxWhy("bars", true)}>
                <div className="flex h-7 items-center">
                  <Why reason={fxWhy("bars", true)}>
                    <Switch aria-label="Cinematic bars" checked={prefs.effects.bars} disabled={!!fxWhy("bars", true)} onCheckedChange={(v) => fx({ bars: v })} />
                  </Why>
                </div>
              </Row>
              <Row label="Colour boost" hint={fxWhy("pop", true)}>
                <div className="flex h-7 items-center">
                  <Why reason={fxWhy("pop", true)}>
                    <Switch aria-label="Colour boost" checked={prefs.effects.pop} disabled={!!fxWhy("pop", true)} onCheckedChange={(v) => fx({ pop: v })} />
                  </Why>
                </div>
              </Row>
              <Row label="Sharpen" hint={fxWhy("sharpen", true)}>
                <div className="flex h-7 items-center">
                  <Why reason={fxWhy("sharpen", true)}>
                    <Switch aria-label="Sharpen" checked={prefs.effects.sharpen} disabled={!!fxWhy("sharpen", true)} onCheckedChange={(v) => fx({ sharpen: v })} />
                  </Why>
                </div>
              </Row>
            </TabsContent>

            <TabsContent value="output" className="flex flex-col divide-y divide-line outline-none">
              <Row label="Container" hint={copy ? COPY_WHY : audioFormat || gif ? "Fixed by the format" : undefined}>
                <Why reason={copy ? COPY_WHY : containers.length === 0 ? "Fixed by the format" : null}>
                <Select
                  value={container ?? "none"}
                  onValueChange={(v) => set({ container: v === defaultContainer ? null : (v as Container) })}
                  disabled={copy || containers.length === 0}
                >
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {containers.map((c) => {
                      const bad = (prefs.audioCodec === "aac" || prefs.audioCodec === "mp3") && !containerTakes(c, prefs.audioCodec) ? prefs.audioCodec.toUpperCase() : prefs.audioCodec === "opus" && !containerTakes(c, "opus") ? "Opus" : null;
                      return (
                        <SelectItem key={c} value={c} disabled={!!bad} reason={bad ? `Doesn't support ${bad} audio` : undefined}>
                          {CONTAINER_LABEL[c]}
                        </SelectItem>
                      );
                    })}
                    {containers.length === 0 && <SelectItem value="none">{ext ? ext.toUpperCase() : "None"}</SelectItem>}
                  </SelectContent>
                </Select>
                </Why>
              </Row>
              <Row label="File name">
                <div className="flex">
                  <Input className="rounded-r-none" aria-label="File name" value={name} onChange={(e) => onName(e.target.value)} />
                  <span className="flex h-7 items-center rounded-r-md border border-l-0 border-line-strong bg-app px-2 text-xs text-fg-muted">.{ext || "…"}</span>
                </div>
              </Row>
              <Row label="Export folder">
                <div className="flex items-center gap-2">
                  <span className="min-w-0 flex-1 truncate text-xs text-fg tabular" title={exportDir} data-selectable>
                    {exportDir}
                  </span>
                  {outputDir && (
                    <Button size="sm" variant="ghost" onClick={() => onExportDir(null)}>
                      Default
                    </Button>
                  )}
                  <Button
                    size="sm"
                    onClick={async () => {
                      const dir = await pickFolder({ directory: true, title: "Export folder" });
                      if (typeof dir === "string") onExportDir(dir);
                    }}
                  >
                    Change…
                  </Button>
                  <Button variant="ghost" size="icon-sm" aria-label="Open export folder" onClick={() => void api.ensureDir(exportDir).then(() => api.openPath(exportDir)).catch((e) => toast.error(errorText(e)))}>
                    <FolderOpen />
                  </Button>
                </div>
              </Row>
            </TabsContent>

            <TabsContent value="presets" className="flex flex-col outline-none">
              <div className="flex flex-col divide-y divide-line">
                {all.map((p, i) => {
                  const builtin = i < BUILTIN_PRESETS.length;
                  const active = sameSettings(prefs, p.settings);
                  return (
                    <div key={`${builtin}-${p.name}`} className="flex h-8 items-center gap-2">
                      <span className="min-w-0 flex-1 truncate text-sm text-fg">{p.name}</span>
                      {active && <span className="text-2xs text-fg-faint">Current</span>}
                      <Why reason={active ? "Already applied" : null}>
                        <Button size="sm" variant="secondary" disabled={active} onClick={() => set({ ...p.settings })}>
                          Apply
                        </Button>
                      </Why>
                      {builtin ? (
                        <span className="size-6" />
                      ) : (
                        <Button size="icon-sm" variant="danger-ghost" aria-label={`Delete ${p.name}`} onClick={() => set({ presets: prefs.presets.filter((x) => x.name !== p.name) })}>
                          <Trash2 />
                        </Button>
                      )}
                    </div>
                  );
                })}
              </div>
              <div className="mt-4 flex items-center gap-2">
                <Input aria-label="Preset name" placeholder="Preset name" value={presetName} onChange={(e) => setPresetName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && savePreset()} />
                <Why reason={presetName.trim() ? null : "Name the preset first"} className="shrink-0">
                  <Button variant="secondary" disabled={!presetName.trim()} onClick={savePreset}>
                    Save current
                  </Button>
                </Why>
              </div>
            </TabsContent>
          </DialogBody>
        </Tabs>
        <DialogFooter className="flex-col items-stretch gap-2">
          <div className="flex items-center justify-between gap-2">
            <span className={`min-w-0 flex-1 truncate text-xs tabular ${preview?.error ? "text-warning" : "text-fg"}`}>
              {preview?.error ?? summaryText(s, g.kind, copy, gif, estimate)}
            </span>
            <DialogClose asChild>
              <Button variant="primary">Done</Button>
            </DialogClose>
          </div>
          <div className="flex items-start gap-2">
            <code className="line-clamp-2 min-w-0 flex-1 font-mono text-2xs break-all text-fg-muted" data-selectable>
              {preview?.command ?? ""}
            </code>
            <Why reason={preview?.command ? null : "No command yet"}>
              <Button variant="ghost" size="icon-sm" aria-label="Copy command" disabled={!preview?.command} onClick={copyCommand}>
                <Copy />
              </Button>
            </Why>
          </div>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

