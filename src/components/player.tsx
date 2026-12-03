import { Film, FolderOpen, Pause, Play, Repeat, Volume2, VolumeX } from "lucide-react";
import { type Ref, useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState } from "react";
import { EmptyState } from "@/components/shell";
import { MIN_SEL, type Selection, Timeline } from "@/components/timeline";
import { Button } from "@/components/ui/button";
import { Kbd, Spinner } from "@/components/ui/misc";
import { Progress } from "@/components/ui/progress";
import { Slider } from "@/components/ui/slider";
import { Tooltip } from "@/components/ui/tooltip";
import { formatTime } from "@/lib/time";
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
}

export type PlayerStatus =
  | { kind: "idle" }
  | { kind: "loading" }
  | { kind: "proxy"; percent: number | null; transcode: boolean }
  | { kind: "ready" }
  | { kind: "error"; message: string };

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
  src,
  status,
  fps,
  duration,
  sel,
  frames,
  hasMedia,
  onDuration,
  onSel,
  onVideoError,
  onOpen,
  onCancelProxy,
  onRetry,
}: {
  ref: Ref<PlayerHandle>;
  src: string | null;
  status: PlayerStatus;
  fps: number;
  duration: number;
  sel: Selection;
  frames: (string | null)[];
  hasMedia: boolean;
  onDuration: (d: number) => void;
  onSel: (s: Selection) => void;
  onVideoError: (message: string) => void;
  onOpen: () => void;
  onCancelProxy: () => void;
  onRetry: () => void;
}) {
  const video = useRef<HTMLVideoElement>(null);
  const [playing, setPlaying] = useState(false);
  const [time, setTime] = useState(0);
  const [{ volume, muted }, setVol] = useState(loadVolume);
  const [loop, setLoop] = useState(false);
  const scrubbing = useRef(false);
  const wasPlaying = useRef(false);
  const selRef = useRef(sel);
  selRef.current = sel;
  const loopRef = useRef(loop);
  loopRef.current = loop;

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

  // New source: reset transport state.
  useEffect(() => {
    setPlaying(false);
    setTime(0);
    setLoop(false);
  }, [src]);

  // Smooth playhead + selection looping. requestAnimationFrame is far finer than `timeupdate`.
  useEffect(() => {
    let raf = 0;
    let last = -1;
    const tick = () => {
      const v = video.current;
      if (v) {
        const s = selRef.current;
        if (loopRef.current && !v.paused && !scrubbing.current && (v.currentTime >= s.end || v.currentTime < s.start - 0.25)) {
          v.currentTime = s.start;
        }
        if (Math.abs(v.currentTime - last) > 0.001) {
          last = v.currentTime;
          setTime(v.currentTime);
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
      const fast = (v as HTMLVideoElement & { fastSeek?: (t: number) => void }).fastSeek;
      if (!final && fast) fast.call(v, clamped);
      else v.currentTime = clamped;
      setTime(clamped);
    },
    [duration],
  );

  const togglePlay = useCallback(() => {
    const v = video.current;
    if (!v || !hasMedia) return;
    if (v.paused) {
      if (loopRef.current && (v.currentTime >= selRef.current.end - 0.05 || v.currentTime < selRef.current.start)) v.currentTime = selRef.current.start;
      else if (v.ended) v.currentTime = 0;
      void v.play().catch(() => {});
    } else v.pause();
  }, [hasMedia]);

  const now = () => video.current?.currentTime ?? 0;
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
        const index = Math.round(v.currentTime / frame) + n;
        seek(Math.max(0, index * frame + frame * 0.25));
      },
      // Setting in after out (or out before in) starts a new range from that point.
      setIn: () => {
        const t = now();
        const s = selRef.current;
        if (t > duration - MIN_SEL) return;
        onSel(t < s.end - MIN_SEL ? { start: t, end: s.end } : { start: t, end: duration });
      },
      setOut: () => {
        const t = now();
        const s = selRef.current;
        if (t < MIN_SEL) return;
        onSel(t > s.start + MIN_SEL ? { start: s.start, end: t } : { start: 0, end: t });
      },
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
          v.currentTime = selRef.current.start;
          void v.play().catch(() => {});
        }
      },
    }),
    [togglePlay, seek, frame, duration, onSel],
  );
  useImperativeHandle(ref, () => actions, [actions]);

  const ready = status.kind === "ready";
  const length = Math.max(0, sel.end - sel.start);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="relative flex min-h-0 flex-1 items-center justify-center bg-black">
        {src && (
          <video
            ref={video}
            src={src}
            className={cn("size-full object-contain", !ready && "invisible")}
            preload="auto"
            playsInline
            onClick={togglePlay}
            onLoadedMetadata={(e) => {
              const v = e.currentTarget;
              v.volume = volume;
              v.muted = muted;
              if (Number.isFinite(v.duration) && v.duration > 0) onDuration(v.duration);
            }}
            onPlay={() => setPlaying(true)}
            onPause={() => setPlaying(false)}
            onError={(e) => onVideoError(e.currentTarget.error?.message || "The video could not be played")}
          />
        )}
        {status.kind === "idle" && (
          <div className="absolute inset-0 bg-panel">
            <EmptyState
              icon={<Film />}
              title="Open a clip"
              description={
                <>
                  Pick one from the list, drop a video here, or press <Kbd>Ctrl</Kbd> <Kbd>O</Kbd>.
                </>
              }
              action={
                <Button onClick={onOpen}>
                  <FolderOpen />
                  Open file
                </Button>
              }
            />
          </div>
        )}
        {status.kind === "loading" && <Spinner className="absolute size-4 text-white" />}
        {status.kind === "proxy" && (
          <div className="absolute flex w-64 flex-col items-center gap-2 text-center">
            <div className="text-sm text-white">Preparing preview…</div>
            <Progress value={status.percent} className="bg-white/20" />
            <div className="text-xs text-white/70">
              {status.transcode ? "This format needs converting to play here. Exports still use the original." : "Repackaging so it can play here."}
            </div>
            <Button size="sm" variant="ghost" className="text-white/70 hover:bg-white/10 hover:text-white" onClick={onCancelProxy}>
              Cancel
            </Button>
          </div>
        )}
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
      <div className="@container shrink-0 border-t border-line">
        <Timeline
          duration={hasMedia ? duration : 0}
          time={time}
          sel={sel}
          frames={frames}
          onSel={onSel}
          onSeek={seek}
          onScrub={(active) => {
            const v = video.current;
            scrubbing.current = active;
            if (!v) return;
            if (active) {
              wasPlaying.current = !v.paused;
              v.pause();
            } else if (wasPlaying.current) void v.play().catch(() => {});
          }}
        />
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
            className="hidden w-16 @2xl:flex"
            aria-label="Volume"
            min={0}
            max={1}
            step={0.05}
            value={[muted ? 0 : volume]}
            disabled={!ready}
            onValueChange={([v]) => setVol({ volume: v ?? 1, muted: false })}
          />
          <div className="ml-auto flex min-w-0 items-center gap-1">
            <Tooltip label={<>Set in at playhead <Kbd>I</Kbd></>}>
              <Button variant="ghost" size="sm" disabled={!ready} onClick={() => actions.setIn()}>
                Set in
              </Button>
            </Tooltip>
            <Tooltip label={<>Jump to in <Kbd>Shift</Kbd> <Kbd>I</Kbd></>}>
              <button
                type="button"
                className="hidden h-6 rounded-sm px-1 text-xs text-fg-muted tabular hover:bg-hover hover:text-fg disabled:opacity-50 @xl:block"
                disabled={!ready}
                onClick={() => seek(sel.start)}
              >
                {formatTime(sel.start)}
              </button>
            </Tooltip>
            <span className="hidden text-xs text-fg-faint @xl:inline">–</span>
            <Tooltip label={<>Jump to out <Kbd>Shift</Kbd> <Kbd>O</Kbd></>}>
              <button
                type="button"
                className="hidden h-6 rounded-sm px-1 text-xs text-fg-muted tabular hover:bg-hover hover:text-fg disabled:opacity-50 @xl:block"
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
            <span className="flex items-baseline gap-1 px-1 text-xs whitespace-nowrap" title="Selection length">
              <span className="hidden text-fg-faint @2xl:inline">Length</span>
              <span className="min-w-12 text-right font-medium text-fg tabular">{formatTime(length)}</span>
            </span>
            <Tooltip label="Play selection on a loop">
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
