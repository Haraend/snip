import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { api, type ExportEvent, type ExportProgress, type Outcome, type QueueSnapshot } from "./api.ts";
import type { Result } from "./queue.ts";

const EMPTY: QueueSnapshot = { jobs: [], paused: false };

/**
 * The export queue as the backend reports it, the running job's progress, and what the last
 * finished job left (result row, failure line, toasts). `onExported` hears every file made.
 */
export function useQueue(onExported: (o: Outcome) => void) {
  const [snapshot, setSnapshot] = useState<QueueSnapshot>(EMPTY);
  const [progress, setProgress] = useState<{ id: string; progress: ExportProgress } | null>(null);
  const [result, setResult] = useState<Result | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const exported = useRef(onExported);
  exported.current = onExported;

  useEffect(() => {
    let stale = false;
    const queue = listen<QueueSnapshot>("queue", ({ payload }) => setSnapshot(payload));
    void api.queueList().then((s) => !stale && setSnapshot(s)).catch(() => {});
    const exports = listen<ExportEvent>("export", ({ payload: e }) => {
      if (e.state === "running") {
        if (e.progress) setProgress({ id: e.id, progress: e.progress });
        return;
      }
      setProgress(null);
      const outcomes = e.outcomes ?? [];
      const failures = e.failures ?? [];
      const first = outcomes[0];
      if (first || failures.length > 0) setResult({ outcomes, entry: null, copied: e.copied, failures });
      if (first) {
        exported.current(first);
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
      stale = true;
      void queue.then((f) => f());
      void exports.then((f) => f());
    };
  }, []);

  const running = snapshot.jobs.find((j) => j.state === "running");
  const clearNotes = useCallback(() => {
    setResult(null);
    setFailure(null);
  }, []);
  return {
    jobs: snapshot.jobs,
    paused: snapshot.paused,
    /** Progress of the running job; null before its first tick. */
    progress: running && progress?.id === running.id ? progress.progress : null,
    result,
    setResult,
    failure,
    setFailure,
    clearNotes,
  };
}

export type QueueState = ReturnType<typeof useQueue>;
