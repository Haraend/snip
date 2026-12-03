import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { Download, FolderSearch, Wrench } from "lucide-react";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/misc";
import { Progress } from "@/components/ui/progress";
import { api, errorText, type FetchProgress, type ToolsStatus } from "@/lib/api";
import { formatBytes } from "@/lib/utils";

/** Pick an ffmpeg binary or its folder; returns the path or null. */
export async function locateFfmpeg(os: string): Promise<string | null> {
  const picked = await open({
    title: "Locate ffmpeg",
    multiple: false,
    directory: false,
    filters: os === "windows" ? [{ name: "ffmpeg", extensions: ["exe"] }] : undefined,
  });
  return typeof picked === "string" ? picked : null;
}

/** Download the app-managed ffmpeg with progress; resolves when done or failed. */
export function useFfmpegDownload(onDone: () => Promise<void>) {
  const [progress, setProgress] = useState<FetchProgress | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    const un = listen<FetchProgress>("ffmpeg-download", (e) => setProgress(e.payload));
    return () => {
      void un.then((f) => f());
    };
  }, []);
  const start = async () => {
    setBusy(true);
    setError(null);
    setProgress(null);
    try {
      await api.installFfmpeg();
      await onDone();
    } catch (e) {
      const msg = errorText(e);
      if (msg !== "Cancelled") setError(msg);
    } finally {
      setBusy(false);
      setProgress(null);
    }
  };
  return { progress, busy, error, start, cancel: () => void api.cancelInstall() };
}

export function DownloadProgress({ progress, onCancel }: { progress: FetchProgress | null; onCancel: () => void }) {
  const label = !progress
    ? "Connecting…"
    : progress.phase === "extract"
      ? "Unpacking…"
      : `Downloading ${formatBytes(progress.done)}${progress.total ? ` of ${formatBytes(progress.total)}` : ""}${progress.parts > 1 ? ` (${progress.part} of ${progress.parts})` : ""}`;
  const value = progress?.phase === "download" && progress.total ? progress.done / progress.total : null;
  return (
    <div className="flex w-72 flex-col gap-2">
      <div className="flex items-center justify-between gap-2 text-xs text-fg-muted tabular">
        <span className="truncate">{label}</span>
        <Button size="sm" variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
      </div>
      <Progress value={value} />
    </div>
  );
}

/** First-run panel when no ffmpeg is found. */
export function FfmpegSetup({
  status,
  checking,
  os,
  onLocated,
  onRecheck,
}: {
  status: ToolsStatus | null;
  checking: boolean;
  os: string;
  onLocated: (path: string) => Promise<void>;
  onRecheck: () => Promise<void>;
}) {
  const dl = useFfmpegDownload(onRecheck);
  const [locateError, setLocateError] = useState<string | null>(null);
  if (checking && !dl.busy) {
    return (
      <div className="flex h-full items-center justify-center">
        <Spinner />
      </div>
    );
  }
  const size = os === "windows" ? "about 120 MB" : os === "macos" ? "about 60 MB" : "about 45 MB";
  return (
    <div className="flex h-full flex-col items-center justify-center gap-4 p-8 text-center">
      <div className="flex size-8 items-center justify-center rounded-md border border-line text-fg-muted [&_svg]:size-4">
        <Wrench />
      </div>
      <div className="flex max-w-sm flex-col gap-1">
        <div className="text-sm font-medium">Snip needs ffmpeg</div>
        <div className="text-xs text-fg-muted">
          ffmpeg is the free tool that reads and exports the video. Download a copy for Snip ({size}
          {status?.downloadSource ? ` from ${status.downloadSource}` : ""}), or point Snip at one you already have.
        </div>
      </div>
      {dl.busy ? (
        <DownloadProgress progress={dl.progress} onCancel={dl.cancel} />
      ) : (
        <div className="flex items-center gap-2">
          {status?.canDownload && (
            <Button variant="primary" onClick={() => void dl.start()}>
              <Download />
              Download ffmpeg
            </Button>
          )}
          <Button
            onClick={async () => {
              setLocateError(null);
              const p = await locateFfmpeg(os);
              if (p) await onLocated(p).catch((e) => setLocateError(errorText(e)));
            }}
          >
            <FolderSearch />
            Locate…
          </Button>
        </div>
      )}
      {(dl.error || locateError || (status?.error && status.error !== "ffmpeg was not found on this computer")) && (
        <div className="max-w-sm text-xs break-words text-danger" data-selectable>
          {dl.error ?? locateError ?? status?.error}
        </div>
      )}
    </div>
  );
}
