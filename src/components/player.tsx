import { AudioLines, Camera, Film, FolderOpen, ListPlus, Pause, Play, Plus, Redo2, Repeat, Undo2, Volume2, VolumeX } from "lucide-react";
import { type Ref, useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState } from "react";
import { CropFrame } from "@/components/crop-frame";
import { EmptyState } from "@/components/shell";
import { SegmentStrip } from "@/components/segment-strip";
import { Timeline } from "@/components/timeline";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuCheckboxItem, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuShortcut, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Kbd, Spinner } from "@/components/ui/misc";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { toast } from "sonner";
import { Slider } from "@/components/ui/slider";
import { Tooltip, Why } from "@/components/ui/tooltip";
import { api, errorText, type ExportSettings, fileUrl, type OpenInfo, type Probe } from "@/lib/api";
import { displaySize, type Frame } from "@/lib/frame";
import { liveHeight, type PlayerStatus } from "@/lib/playback";
import { activate, activeOf, add, hit, MAX_VOLUME, move, outLength, parseLength, remove, setIn, setLength, setOut, type Segments, setSpeed, setVolume, SPEEDS, speedOf, step, stepSpeed, toggleMute, volumeOf } from "@/lib/segments";
import { formatTime } from "@/lib/time";
import { usePlayback } from "@/lib/use-playback";
import { cn } from "@/lib/utils";

export interface PlayerHandle {
  togglePlay(): void;
  seekBy(seconds: number): void;
  step(frames: number): void;
  setIn(): void;
  setOut(): void;
  jumpIn(): void;
  jumpOut(): void;
  toggleMute(): void;
  playSelection(): void;
  addSegment(): void;
  removeSegment(): void;
  prevSegment(): void;
  nextSegment(): void;
  toStart(): void;
  toEnd(): void;
  /** Change the volume by `delta` (0..1 scale). */
  volumeBy(delta: number): void;
  /** Save the frame at the playhead as a PNG in the export folder. */
  grabFrame(): void;
  seekTo(seconds: number): void;
  /** Source time of the playhead. */
  position(): number;
  /** Let go of the file (so it can be renamed or moved); the next open loads it again. */
  release(): void;
  /** Move the active segment by one second, or one frame with `fine`. */
  moveSegment(dir: -1 | 1, fine: boolean): void;
  focusLength(): void;
  /** Step the active segment's export speed down (-1) or up (1). */
  speedBy(dir: -1 | 1): void;
  /** Mute the active segment's export audio, or restore it. */
  muteSegment(): void;
}

const speedText = (v: number) => `${v}×`;

export type { PlayerStatus };

const VOLUME_KEY = "snip.volume";

function loadVolume(): { volume: number; muted: boolean } {
  try {
    const v = JSON.parse(localStorage.getItem(VOLUME_KEY) ?? "null");
    if (v && typeof v.volume === "number") return { volume: Math.min(1, Math.max(0, v.volume)), muted: !!v.muted };
  } catch {
    /* storage unavailable */
  }
  return { volume: 1, muted: false };
}

export function Player({
  ref,
  open,
  video: info,
  status,
  fps,
  duration,
  segments,
  frames,
  hasMedia,
  onDuration,
  onSegments,
  onHold,
  canUndo,
  canRedo,
  onHistory,
  onStatus,
  onOpen,
  onRetry,
  inReel,
  onToggleReel,
  frameSettings,
  onFrame,
}: {
  ref: Ref<PlayerHandle>;
  open: OpenInfo | null;
  video: Probe["video"];
  status: PlayerStatus;
  fps: number;
  duration: number;
  segments: Segments;
  frames: (string | null)[];
  hasMedia: boolean;
  onDuration: (d: number) => void;
  onSegments: (s: Segments) => void;
  /** A drag on the timeline starts (true) or ends (false): its edits are one undo step. */
  onHold: (on: boolean) => void;
  canUndo: boolean;
  canRedo: boolean;
  onHistory: (dir: "undo" | "redo") => void;
  onStatus: (s: PlayerStatus) => void;
  onOpen: () => void;
  onRetry: () => void;
  inReel: boolean;
  /** Add the open video to the reel, or remove it. */
  onToggleReel: () => void;
  /** The export settings while the crop frame is to be drawn, else null. */
  frameSettings: ExportSettings | null;
  onFrame: (f: Frame) => void;
}) {
  const video = useRef<HTMLVideoElement>(null);
  const pb = usePlayback(video, open, { status: onStatus, duration: onDuration });
  const pbRef = useRef(pb);
  pbRef.current = pb;
  const [playing, setPlaying] = useState(false);
  const [time, setTime] = useState(0);
  const [{ volume, muted }, setVol] = useState(loadVolume);
  const [loop, setLoop] = useState(false);
  const lengthInput = useRef<HTMLInputElement>(null);
  const [lengthText, setLengthText] = useState<string | null>(null);
  const scrubbing = useRef(false);
  const wasPlaying = useRef(false);
  const sel = activeOf(segments);
  const selRef = useRef(sel);
  selRef.current = sel;
  const segRef = useRef(segments);
  segRef.current = segments;
  const loopRef = useRef(loop);
  loopRef.current = loop;
  const volRef = useRef(volume);
  volRef.current = muted ? 0 : volume;

  // Persist volume; apply to the element.
  useEffect(() => {
    const v = video.current;
    if (v) {
      v.volume = volume;
      v.muted = muted;
    }
    try {
      localStorage.setItem(VOLUME_KEY, JSON.stringify({ volume, muted }));
    } catch {
      /* storage unavailable */
    }
  }, [volume, muted]);

  // New file: reset transport state.
  useEffect(() => {
    setPlaying(false);
    setTime(0);
    setLoop(false);
  }, [open]);

  // Smooth playhead + selection looping. requestAnimationFrame is far finer than `timeupdate`.
  useEffect(() => {
    let raf = 0;
    let last = -1;
    const tick = () => {
      const v = video.current;
      if (v) {
        const s = selRef.current;
        const at = pbRef.current.position();
        // The preview plays a segment as it will export: its speed, and its volume on top of the player's.
        const inside = segRef.current.list[hit(segRef.current, at)];
        const rate = inside ? speedOf(inside) : 1;
        if (v.playbackRate !== rate) v.playbackRate = rate;
        const vol = Math.min(1, volRef.current * (inside ? volumeOf(inside) : 1));
        if (v.volume !== vol) v.volume = vol;
        if (loopRef.current && !v.paused && !scrubbing.current && (at >= s.end || at < s.start - 0.25)) {
          pbRef.current.seek(s.start, true);
        }
        if (Math.abs(at - last) > 0.001) {
          last = at;
          setTime(at);
        }
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, []);

  const seek = useCallback(
    (t: number, final = true) => {
      const v = video.current;
      if (!v || !Number.isFinite(t)) return;
      const clamped = Math.min(Math.max(t, 0), duration || v.duration || 0);
      pbRef.current.seek(clamped, final);
      setTime(clamped);
    },
    [duration],
  );

  const togglePlay = useCallback(() => {
    const v = video.current;
    if (!v || !hasMedia) return;
    if (v.paused) {
      const at = pbRef.current.position();
      if (loopRef.current && (at >= selRef.current.end - 0.05 || at < selRef.current.start)) seek(selRef.current.start);
      else if (v.ended) seek(0);
      void v.play().catch(() => {});
    } else v.pause();
  }, [hasMedia, seek]);

  const now = () => pbRef.current.position();
  // Activating a segment also puts the playhead at its start.
  const goTo = useCallback(
    (next: Segments) => {
      if (next === segRef.current) return;
      onSegments(next);
      seek(activeOf(next).start);
    },
    [onSegments, seek],
  );
  const frame = 1 / (fps > 0 ? fps : 30);

  const actions = useMemo<PlayerHandle>(
    () => ({
      togglePlay,
      seekBy: (s) => seek(now() + s),
      step: (n) => {
        const v = video.current;
        if (!v) return;
        v.pause();
        // Land inside the target frame so rounding never shows the neighbour.
        const index = Math.round(now() / frame) + n;
        seek(Math.max(0, index * frame + frame * 0.25));
      },
      // Setting in after out (or out before in) starts a new range from that point.
      setIn: () => {
        if (duration > 0) onSegments(setIn(segRef.current, now(), duration));
      },
      setOut: () => {
        if (duration > 0) onSegments(setOut(segRef.current, now(), duration));
      },
      addSegment: () => {
        const next = duration > 0 ? add(segRef.current, now(), duration) : null;
        if (next) onSegments(next);
      },
      removeSegment: () => onSegments(remove(segRef.current)),
      prevSegment: () => goTo(step(segRef.current, -1)),
      nextSegment: () => goTo(step(segRef.current, 1)),
      toStart: () => seek(0),
      toEnd: () => seek(duration),
      volumeBy: (d) => setVol((v) => ({ volume: Math.min(1, Math.max(0, Math.round(((v.muted ? 0 : v.volume) + d) * 100) / 100)), muted: false })),
      grabFrame: () => {
        if (!open || status.kind !== "ready") return;
        api.saveFrame(open.path, now()).then(
          (f) => toast.success("Frame saved", { description: `${f.name}${f.copied ? " · copied" : ""}` }),
          (e) => toast.error("Could not save the frame", { description: errorText(e) }),
        );
      },
      seekTo: seek,
      position: now,
      release: () => {
        const v = video.current;
        if (!v) return;
        v.pause();
        v.removeAttribute("src");
        v.load();
      },
      moveSegment: (dir, fine) => {
        if (duration <= 0) return;
        const cur = segRef.current;
        const next = move(cur, cur.active, dir * (fine ? frame : 1), duration);
        if (next === cur) return;
        onSegments(next);
        seek(activeOf(next).start);
      },
      focusLength: () => {
        lengthInput.current?.focus();
        lengthInput.current?.select();
      },
      speedBy: (dir) => onSegments(stepSpeed(segRef.current, dir)),
      muteSegment: () => onSegments(toggleMute(segRef.current)),
      jumpIn: () => seek(selRef.current.start),
      jumpOut: () => seek(selRef.current.end),
      toggleMute: () => setVol((v) => ({ ...v, muted: !v.muted })),
      playSelection: () => {
        const v = video.current;
        if (!v) return;
        const on = !loopRef.current;
        setLoop(on);
        loopRef.current = on;
        if (on) {
          seek(selRef.current.start);
          void v.play().catch(() => {});
        }
      },
    }),
    [togglePlay, seek, frame, duration, onSegments, goTo, open, status.kind],
  );
  useImperativeHandle(ref, () => actions, [actions]);

  // A double-click on the crop frame resets it and leaves playback as it was before the first click.
  const playedBefore = useRef(false);
  const boxClick = useCallback(() => {
    playedBefore.current = !video.current?.paused;
    togglePlay();
  }, [togglePlay]);
  const boxDouble = useCallback(() => {
    const v = video.current;
    if (!v || v.paused === !playedBefore.current) return;
    if (playedBefore.current) void v.play().catch(() => {});
    else v.pause();
  }, []);

  const ready = status.kind === "ready";
  const display = useMemo(() => (info ? displaySize(info) : null), [info]);
  const length = Math.max(0, sel.end - sel.start);
  const speed = speedOf(sel);
  const segVolume = volumeOf(sel);
  const altered = speed !== 1;
  // Live stream: while it restarts at a new time, show the nearest filmstrip frame.
  const still = pb.pending !== null && frames.length && duration > 0 ? frames[Math.min(frames.length - 1, Math.floor((pb.pending / duration) * frames.length))] : null;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="relative flex min-h-0 flex-1 items-center justify-center bg-black">
        <video
          ref={video}
          className={cn("size-full object-contain", !ready && "invisible")}
          preload="auto"
          playsInline
          onClick={togglePlay}
          onLoadedMetadata={(e) => {
            const v = e.currentTarget;
            v.volume = volume;
            v.muted = muted;
          }}
          onPlay={() => setPlaying(true)}
          onPause={() => setPlaying(false)}
        />
        {still && <img src={fileUrl(still)} alt="" draggable={false} className="pointer-events-none absolute size-full object-contain" />}
        {ready && display && frameSettings && <CropFrame display={display} settings={frameSettings} onFrame={onFrame} onClick={boxClick} onDouble={boxDouble} />}
        {pb.mode === "live" && ready && (
          <span className="pointer-events-none absolute top-2 left-2 rounded-sm bg-overlay px-1 text-2xs text-fg-muted tabular">Preview transcoded · {liveHeight(info)}p</span>
        )}
        {status.kind === "idle" && (
          <div className="absolute inset-0 bg-panel">
            <EmptyState
              icon={<Film />}
              title="Open a clip"
              action={
                <Button onClick={onOpen}>
                  <FolderOpen />
                  Open file <Kbd>Ctrl</Kbd> <Kbd>O</Kbd>
                </Button>
              }
            />
          </div>
        )}
        {status.kind === "loading" && <Spinner className="absolute size-4 text-white" />}
        {status.kind === "error" && (
          <div className="absolute flex max-w-sm flex-col items-center gap-2 px-4 text-center">
            <div className="text-sm text-white">Can't play this file</div>
            <div className="text-xs break-words text-white/70" data-selectable>
              {status.message}
            </div>
            <Button size="sm" onClick={onRetry}>
              Try again
            </Button>
          </div>
        )}
      </div>
      {/* The export bar draws the reel strip here. */}
      <div id="reel-slot" className="shrink-0" />
      <div className="@container shrink-0 border-t border-line">
        <Timeline
          duration={hasMedia ? duration : 0}
          time={time}
          segments={segments}
          frames={frames}
          onSegments={onSegments}
          onSeek={seek}
          onScrub={(active) => {
            const v = video.current;
            scrubbing.current = active;
            onHold(active);
            if (!v) return;
            if (active) {
              wasPlaying.current = !v.paused;
              v.pause();
            } else if (wasPlaying.current) void v.play().catch(() => {});
          }}
        />
        <SegmentStrip segments={segments} onActivate={(i) => goTo(activate(segments, i))} onRemove={(i) => onSegments(remove(segments, i))} />
        <div className="flex h-10 items-center gap-2 px-3 pb-2">
          <Tooltip label={<>Play / pause <Kbd>Space</Kbd></>}>
            <Button variant="ghost" size="icon" aria-label={playing ? "Pause" : "Play"} disabled={!ready} onClick={togglePlay}>
              {playing ? <Pause /> : <Play />}
            </Button>
          </Tooltip>
          <span className="text-xs whitespace-nowrap text-fg-muted tabular">
            <span className="text-fg">{formatTime(time)}</span> / {formatTime(duration)}
          </span>
          <Tooltip label={<>Mute <Kbd>M</Kbd></>}>
            <Button variant="ghost" size="icon" aria-label={muted ? "Unmute" : "Mute"} disabled={!ready} onClick={() => setVol((v) => ({ ...v, muted: !v.muted }))}>
              {muted || volume === 0 ? <VolumeX /> : <Volume2 />}
            </Button>
          </Tooltip>
          <Slider
            className="hidden w-16 @3xl:flex"
            aria-label="Volume"
            min={0}
            max={1}
            step={0.05}
            value={[muted ? 0 : volume]}
            disabled={!ready}
            onValueChange={([v]) => setVol({ volume: v ?? 1, muted: false })}
          />
          <Tooltip label={<>Save frame as PNG <Kbd>Ctrl</Kbd> <Kbd>Shift</Kbd> <Kbd>S</Kbd></>}>
            <Button variant="ghost" size="icon" className="hidden @xl:inline-flex" aria-label="Save frame" disabled={!ready} onClick={() => actions.grabFrame()}>
              <Camera />
            </Button>
          </Tooltip>
          <div className="ml-auto flex min-w-0 items-center gap-1">
            <Tooltip label={<>Set in at playhead <Kbd>I</Kbd></>}>
              <Button variant="ghost" size="sm" disabled={!ready} onClick={() => actions.setIn()}>
                Set in
              </Button>
            </Tooltip>
            <Tooltip label={<>Jump to in <Kbd>Shift</Kbd> <Kbd>I</Kbd></>}>
              <button
                type="button"
                className={cn("hidden h-6 rounded-sm px-1 text-xs text-fg-muted tabular hover:bg-hover hover:text-fg disabled:opacity-50", altered ? "@3xl:block" : "@xl:block")}
                disabled={!ready}
                onClick={() => seek(sel.start)}
              >
                {formatTime(sel.start)}
              </button>
            </Tooltip>
            <span className={cn("hidden text-xs text-fg-faint", altered ? "@3xl:inline" : "@xl:inline")}>–</span>
            <Tooltip label={<>Jump to out <Kbd>Shift</Kbd> <Kbd>O</Kbd></>}>
              <button
                type="button"
                className={cn("hidden h-6 rounded-sm px-1 text-xs text-fg-muted tabular hover:bg-hover hover:text-fg disabled:opacity-50", altered ? "@3xl:block" : "@xl:block")}
                disabled={!ready}
                onClick={() => seek(sel.end)}
              >
                {formatTime(sel.end)}
              </button>
            </Tooltip>
            <Tooltip label={<>Set out at playhead <Kbd>O</Kbd></>}>
              <Button variant="ghost" size="sm" disabled={!ready} onClick={() => actions.setOut()}>
                Set out
              </Button>
            </Tooltip>
            <label className="flex items-center gap-1 px-1 text-xs whitespace-nowrap" title="Segment length">
              <span className="hidden text-fg-faint @3xl:inline">Length</span>
              <input
                ref={lengthInput}
                value={lengthText ?? (altered ? `${formatTime(length)} → ${formatTime(outLength(sel))}` : formatTime(length))}
                disabled={!ready}
                spellCheck={false}
                aria-label="Segment length"
                className={cn("h-6 rounded-sm border border-transparent bg-transparent px-1 text-right text-xs font-medium text-fg tabular outline-none transition-colors hover:bg-hover focus:border-accent focus:bg-raised", altered && lengthText === null ? "w-28" : "w-14 @xl:w-16")}
                onFocus={(e) => {
                  setLengthText(formatTime(length));
                  e.currentTarget.select();
                }}
                onBlur={() => setLengthText(null)}
                onChange={(e) => setLengthText(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Escape") {
                    e.preventDefault();
                    e.currentTarget.blur();
                  } else if (e.key === "Enter") {
                    e.preventDefault();
                    const secs = parseLength(e.currentTarget.value);
                    if (secs !== null && duration > 0) {
                      const next = setLength(segRef.current, segRef.current.active, secs, duration);
                      if (next !== segRef.current) {
                        onSegments(next);
                        seek(activeOf(next).start);
                      }
                    }
                    e.currentTarget.blur();
                  }
                }}
              />
            </label>
            <DropdownMenu>
              <Tooltip label={<>Segment speed <Kbd>Shift</Kbd> <Kbd>,</Kbd> <Kbd>Shift</Kbd> <Kbd>.</Kbd></>}>
                <DropdownMenuTrigger asChild>
                  <Button
                    variant="ghost"
                    size="sm"
                    aria-label="Segment speed"
                    disabled={!ready}
                    className={cn("px-1 tabular", altered && "bg-accent-subtle text-accent hover:bg-accent-subtle hover:text-accent")}
                  >
                    {speedText(speed)}
                  </Button>
                </DropdownMenuTrigger>
              </Tooltip>
              <DropdownMenuContent align="end" className="min-w-24">
                {SPEEDS.map((v) => (
                  <DropdownMenuCheckboxItem key={v} checked={v === speed} className="tabular" onCheckedChange={() => onSegments(setSpeed(segRef.current, segRef.current.active, v))}>
                    {speedText(v)}
                  </DropdownMenuCheckboxItem>
                ))}
                <DropdownMenuSeparator />
                <DropdownMenuItem onSelect={() => onSegments(toggleMute(segRef.current))}>
                  {segVolume === 0 ? "Unmute segment" : "Mute segment"}
                  <DropdownMenuShortcut>Shift+M</DropdownMenuShortcut>
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
            <Popover>
              <Tooltip label={<>Segment export volume <Kbd>Shift</Kbd> <Kbd>M</Kbd></>}>
                <PopoverTrigger asChild>
                  <Button
                    variant="ghost"
                    size="sm"
                    aria-label="Segment export volume"
                    disabled={!ready}
                    className={cn("hidden px-1 @xl:inline-flex", segVolume !== 1 && "bg-accent-subtle text-accent hover:bg-accent-subtle hover:text-accent")}
                  >
                    {segVolume === 0 ? <VolumeX /> : <AudioLines />}
                    {segVolume !== 1 && segVolume !== 0 && <span className="tabular">{Math.round(segVolume * 100)}%</span>}
                  </Button>
                </PopoverTrigger>
              </Tooltip>
              <PopoverContent className="w-52 p-3">
                <div className="flex items-center justify-between pb-2 text-xs">
                  <span className="text-fg-muted">Segment volume</span>
                  <span className="text-fg tabular">{Math.round(segVolume * 100)}%</span>
                </div>
                <Slider
                  aria-label="Segment volume"
                  min={0}
                  max={MAX_VOLUME}
                  step={0.05}
                  value={[segVolume]}
                  onValueChange={([v]) => onSegments(setVolume(segRef.current, segRef.current.active, v ?? 1))}
                />
              </PopoverContent>
            </Popover>
            <Tooltip label={<>Add segment at playhead <Kbd>N</Kbd></>}>
              <Button variant="ghost" size="icon" aria-label="Add segment" disabled={!ready} onClick={() => actions.addSegment()}>
                <Plus />
              </Button>
            </Tooltip>
            {(["undo", "redo"] as const).map((dir) => {
              const can = dir === "undo" ? canUndo : canRedo;
              const Icon = dir === "undo" ? Undo2 : Redo2;
              return (
                <Why key={dir} reason={can ? null : `Nothing to ${dir}`} className="hidden @2xl:inline-flex">
                  <Tooltip label={dir === "undo" ? <>Undo <Kbd>Ctrl</Kbd> <Kbd>Z</Kbd></> : <>Redo <Kbd>Ctrl</Kbd> <Kbd>Y</Kbd></>}>
                    <Button variant="ghost" size="icon" aria-label={dir === "undo" ? "Undo" : "Redo"} disabled={!can} onClick={() => onHistory(dir)}>
                      <Icon />
                    </Button>
                  </Tooltip>
                </Why>
              );
            })}
            <Tooltip label={<>{inReel ? "Remove from reel" : "Add to reel"} <Kbd>R</Kbd></>}>
              <Button
                variant="ghost"
                size="icon"
                aria-label={inReel ? "Remove from reel" : "Add to reel"}
                aria-pressed={inReel}
                disabled={!ready}
                className={cn(inReel && "bg-accent-subtle text-accent hover:bg-accent-subtle hover:text-accent")}
                onClick={onToggleReel}
              >
                <ListPlus />
              </Button>
            </Tooltip>
            <Tooltip label={<>Play selection on a loop <Kbd>P</Kbd></>}>
              <Button
                variant="ghost"
                size="icon"
                aria-label="Play selection"
                aria-pressed={loop}
                disabled={!ready}
                className={cn(loop && "bg-accent-subtle text-accent hover:bg-accent-subtle hover:text-accent")}
                onClick={() => actions.playSelection()}
              >
                <Repeat />
              </Button>
            </Tooltip>
          </div>
        </div>
      </div>
    </div>
  );
}
