import { type RefObject, useCallback, useEffect, useRef, useState } from "react";
import { api, errorText, type OpenInfo, srcUrl } from "@/lib/api";
import {
  type Clock, DIRECT_TIMEOUT_MS, directDuration, LIVE_DEBOUNCE_MS, LIVE_TIMEOUT_MS, type Mode, originOf, type PlayerStatus, rangesOf, seekAction, toSource, toVideo,
} from "@/lib/playback";

export interface Playback {
  mode: Mode;
  /** Live only: the time being loaded after a seek outside the buffer. */
  pending: number | null;
  /** Source time of the playhead. */
  position(): number;
  seek(t: number, final: boolean): void;
}

/**
 * Plays `open` in the `<video>`: each direct source in turn, then (on an error, an undecodable
 * video track, or no data within 3 s) an ffmpeg live stream. The rest of the app only sees source time.
 */
export function usePlayback(
  video: RefObject<HTMLVideoElement | null>,
  open: OpenInfo | null,
  on: { status(s: PlayerStatus): void; duration(d: number): void },
): Playback {
  const [mode, setMode] = useState<Mode>("direct");
  const [pending, setPending] = useState<number | null>(null);
  const clock = useRef<Clock>({ mode: "direct", origin: 0, streamStart: 0 });
  const pendingRef = useRef<number | null>(null);
  const reloadAt = useRef<((t: number | null, immediately: boolean) => void) | null>(null);
  const onRef = useRef(on);
  onRef.current = on;

  useEffect(() => {
    const v = video.current;
    if (!v) return;
    if (!open) {
      v.removeAttribute("src");
      v.load();
      return;
    }
    let dead = false;
    let index = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let debounce: ReturnType<typeof setTimeout> | undefined;
    let base: string | null = null;
    let loading: number | null = null;
    let generation = 0;
    let resume = false;
    const setPendingTime = (t: number | null) => {
      pendingRef.current = t;
      setPending(t);
    };
    const arm = (ms: number, fail: () => void) => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        if (!dead && v.readyState < 2) fail();
      }, ms);
    };
    const error = (message: string) => onRef.current.status({ kind: "error", message });

    const startLive = async (t: number) => {
      const mine = ++generation;
      clock.current = { mode: "live", origin: 0, streamStart: t };
      setMode("live");
      loading = t;
      try {
        base ??= await api.liveSource(open.path);
      } catch (e) {
        if (!dead) error(errorText(e));
        return;
      }
      if (dead || mine !== generation) return;
      v.src = `${base}?t=${t}&n=${mine}`;
      arm(LIVE_TIMEOUT_MS, () => error("The preview stream did not start"));
    };
    const loadDirect = () => {
      generation++;
      clock.current = { mode: "direct", origin: 0, streamStart: 0 };
      setMode("direct");
      const source = open.sources[index];
      if (!source) return void startLive(0);
      v.src = srcUrl(source);
      arm(DIRECT_TIMEOUT_MS, () => next(false));
    };
    // A direct source failed: the next source after an error, the live stream otherwise.
    const next = (sourceError: boolean) => {
      if (dead) return;
      clearTimeout(timer);
      if (clock.current.mode === "live") return error("The preview stream failed");
      if (sourceError && index + 1 < open.sources.length) {
        index++;
        loadDirect();
      } else {
        void startLive(0);
      }
    };

    const onMeta = () => {
      if (v.videoWidth === 0) {
        // Audio decoded, video did not: unsupported video codec.
        if (clock.current.mode === "live") error("The preview stream has no video");
        else next(false);
        return;
      }
      if (clock.current.mode === "direct") {
        const origin = originOf(rangesOf(v.seekable));
        clock.current.origin = origin;
        const d = directDuration(v.duration, origin);
        if (d > 0) onRef.current.duration(d);
      }
    };
    const onData = () => {
      if (v.videoWidth === 0) return;
      clearTimeout(timer);
      loading = null;
      setPendingTime(null);
      onRef.current.status({ kind: "ready" });
      if (resume) {
        resume = false;
        void v.play().catch(() => {});
      }
    };
    const onError = () => next(true);
    v.addEventListener("loadedmetadata", onMeta);
    v.addEventListener("loadeddata", onData);
    v.addEventListener("error", onError);

    // `null` cancels a reload that is waiting for the pointer to rest.
    reloadAt.current = (t, immediately) => {
      clearTimeout(debounce);
      if (t === null || clock.current.mode !== "live") return;
      const go = () => {
        if (loading === t) return;
        resume ||= !v.paused;
        void startLive(t);
      };
      if (immediately) go();
      else debounce = setTimeout(go, LIVE_DEBOUNCE_MS);
    };

    onRef.current.status({ kind: "loading" });
    setPendingTime(null);
    resume = false;
    if (open.sources.length === 0) void startLive(0);
    else loadDirect();
    return () => {
      dead = true;
      clearTimeout(timer);
      clearTimeout(debounce);
      v.removeEventListener("loadedmetadata", onMeta);
      v.removeEventListener("loadeddata", onData);
      v.removeEventListener("error", onError);
      reloadAt.current = null;
    };
  }, [open, video]);

  const position = useCallback(() => pendingRef.current ?? toSource(clock.current, video.current?.currentTime ?? 0), [video]);

  const seek = useCallback(
    (t: number, final: boolean) => {
      const v = video.current;
      if (!v || !Number.isFinite(t)) return;
      const c = clock.current;
      if (seekAction(c, t, rangesOf(v.buffered)) === "seek") {
        // Dragging in direct mode: the nearest keyframe is fast; the last seek is exact.
        const fast = (v as HTMLVideoElement & { fastSeek?: (t: number) => void }).fastSeek;
        if (!final && c.mode === "direct" && fast) fast.call(v, toVideo(c, t));
        else v.currentTime = toVideo(c, t);
        reloadAt.current?.(null, false);
        if (pendingRef.current !== null) {
          pendingRef.current = null;
          setPending(null);
        }
        return;
      }
      pendingRef.current = t;
      setPending(t);
      reloadAt.current?.(t, final);
    },
    [video],
  );

  return { mode, pending, position, seek };
}
