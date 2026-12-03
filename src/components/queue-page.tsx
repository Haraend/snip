import { ArrowDown, ArrowUp, CircleCheck, Clipboard, ExternalLink, FolderOpen, ListOrdered, Pause, Play, RotateCcw, X } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useState } from "react";
import { toast } from "sonner";
import { fileName, FileActions, run } from "@/components/file-actions";
import { JobProgress } from "@/components/job-progress";
import { EmptyState, PageBody, PageHeader } from "@/components/shell";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/misc";
import { Tooltip, Why } from "@/components/ui/tooltip";
import { api, errorText, type QueueJob } from "@/lib/api";
import { canRetry, focusAfterLeave, isFinished, outputs, runningJob, stepFocus, waiting } from "@/lib/queue";
import { clearFinishedWhy, moveWhy, noFilesWhy, retryWhy } from "@/lib/reasons";
import { formatMB, formatTime } from "@/lib/time";
import type { QueueState } from "@/lib/use-queue";
import { cn } from "@/lib/utils";

const fail = (e: unknown) => toast.error(errorText(e));

/** Cancels a waiting or running job; removes a finished one. Returns where focus goes. */
function dismiss(jobs: QueueJob[], job: QueueJob): string | null {
  if (isFinished(job)) {
    void api.queueRemove(job.id).catch(fail);
    return focusAfterLeave(jobs, job.id);
  }
  void api.queueCancel(job.id).catch(fail);
  return job.id;
}

function move(jobs: QueueJob[], id: string, dir: -1 | 1) {
  const why = moveWhy(jobs, id, dir);
  if (why) toast(why);
  else void api.queueMove(id, dir).catch(fail);
}

function retry(job: QueueJob) {
  const why = retryWhy(job);
  if (why) toast(why);
  else void api.queueRetry(job.id).catch(fail);
}

function withFiles(job: QueueJob, act: (paths: string[]) => void) {
  const why = noFilesWhy(job);
  if (why) toast(why);
  else act(outputs(job));
}

export function QueuePage({ queue }: { queue: QueueState }) {
  const { jobs, paused, progress } = queue;
  const [focused, setFocused] = useState<string | null>(null);
  const current = jobs.find((j) => j.id === focused) ?? null;
  const running = runningJob(jobs);
  const queued = waiting(jobs);
  const clearWhy = clearFinishedWhy(jobs);

  const togglePause = useCallback(() => void api.queuePause(!paused).catch(fail), [paused]);
  const clearFinished = useCallback(() => {
    if (clearFinishedWhy(jobs)) toast(clearFinishedWhy(jobs));
    else void api.queueClearFinished().catch(fail);
  }, [jobs]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (document.querySelector("[role=dialog], [role=listbox], [role=menu]")) return;
      const el = e.target as HTMLElement | null;
      if (el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.isContentEditable)) return;
      const mod = e.ctrlKey || e.metaKey;
      const key = e.key;
      const stop = () => e.preventDefault();
      if (mod && !e.altKey) {
        if (!current) return;
        if (key === "c" || key === "C") {
          if (e.shiftKey) return;
          stop();
          withFiles(current, (p) => void api.copyFiles(p).then(() => toast.success("Copied to clipboard")).catch(fail));
        } else if (key === "Enter" && e.shiftKey) {
          stop();
          withFiles(current, (p) => void api.reveal(p[0]).catch(fail));
        }
        return;
      }
      if (e.altKey) return;
      if (key === "ArrowUp" || key === "ArrowDown") {
        stop();
        const dir = key === "ArrowUp" ? -1 : 1;
        if (e.shiftKey) {
          if (current) move(jobs, current.id, dir);
        } else setFocused(stepFocus(jobs, focused, dir));
      } else if (key === "Delete" || key === "Backspace") {
        stop();
        if (e.shiftKey) clearFinished();
        else if (current) setFocused(dismiss(jobs, current));
      } else if (!e.shiftKey && (key === "p" || key === "P")) {
        stop();
        togglePause();
      } else if (!e.shiftKey && (key === "r" || key === "R")) {
        stop();
        if (current) retry(current);
      } else if (key === "Enter" && !e.shiftKey && el?.tagName !== "BUTTON") {
        stop();
        if (current) withFiles(current, (p) => void api.openPath(p[0]).catch(fail));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [jobs, focused, current, togglePause, clearFinished]);

  const count = [running ? "1 running" : null, queued > 0 ? `${queued} waiting` : null, paused ? "Paused" : null].filter(Boolean).join(" · ");

  return (
    <>
      <PageHeader
        title="Queue"
        description={count && <span className="tabular">{count}</span>}
        actions={
          <>
            <Tooltip label={<>{paused ? "Resume" : "Pause"} <Kbd>P</Kbd></>}>
              <Button onClick={togglePause}>
                {paused ? <Play /> : <Pause />}
                {paused ? "Resume" : "Pause"}
              </Button>
            </Tooltip>
            <Why reason={clearWhy}>
              <Tooltip label={<>Clear finished <Kbd>Shift</Kbd> <Kbd>Delete</Kbd></>}>
                <Button disabled={!!clearWhy} onClick={clearFinished}>
                  Clear finished
                </Button>
              </Tooltip>
            </Why>
          </>
        }
      />
      <PageBody flush className="@container">
        {jobs.length === 0 ? (
          <EmptyState icon={<ListOrdered />} title="No exports" />
        ) : (
          <div className="flex flex-col divide-y divide-line" role="list" aria-label="Exports">
            {jobs.map((job) => (
              <JobRow key={job.id} job={job} jobs={jobs} focused={job.id === focused} progress={job.state === "running" ? progress : null} onFocus={() => setFocused(job.id)} onLeave={(next) => setFocused(next)} />
            ))}
          </div>
        )}
      </PageBody>
    </>
  );
}

const STATE_LABEL = { waiting: "Waiting", running: "Running", done: "Done", failed: "Failed", cancelled: "Cancelled" } as const;

function JobRow({ job, jobs, focused, progress, onFocus, onLeave }: { job: QueueJob; jobs: QueueJob[]; focused: boolean; progress: QueueState["progress"]; onFocus: () => void; onLeave: (next: string | null) => void }) {
  const files = job.outcomes ?? [];
  const first = files[0];
  const name = first ? fileName(first.output) : job.name;
  const total = files.reduce((n, o) => n + o.size, 0);
  const failures = job.failures ?? [];
  let status: ReactNode;
  if (job.state === "running") status = <JobProgress progress={progress} compact />;
  else if (job.state === "done") {
    status = (
      <span className="flex min-w-0 items-center gap-1 text-xs text-fg tabular">
        <CircleCheck className="size-3.5 shrink-0 text-success" />
        <span className="truncate">
          {files.length > 1 ? `${files.length} files · ${formatMB(total)}` : first ? `${formatMB(first.size)} · ${formatTime(first.length)}` : STATE_LABEL.done}
          {failures.length > 0 && <span className="text-danger"> · {failures.length} failed</span>}
        </span>
      </span>
    );
  } else if (job.state === "failed") {
    status = (
      <span className="truncate text-xs text-danger" title={job.error} data-selectable>
        {job.error ?? STATE_LABEL.failed}
      </span>
    );
  } else status = <span className="text-xs text-fg-muted">{STATE_LABEL[job.state]}</span>;

  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: arrow keys are handled by the page
    <div
      role="listitem"
      aria-current={focused}
      onClick={onFocus}
      className={cn("flex h-12 min-w-0 items-center gap-3 px-4", focused ? "bg-active" : "hover:bg-hover")}
    >
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="flex items-center gap-1 text-sm text-fg" title={first?.output ?? job.name}>
          <span className="truncate">{name}</span>
          {job.items > 1 && job.state !== "done" && <span className="shrink-0 text-xs text-fg-muted tabular">{`· ${job.items} files`}</span>}
        </span>
        <span className="truncate text-2xs text-fg-muted tabular">{job.summary}</span>
      </div>
      <div className="flex w-40 min-w-0 items-center justify-end gap-3 @2xl:w-72">{status}</div>
      <div className="flex w-28 shrink-0 items-center justify-end gap-0.5">
        <RowActions job={job} jobs={jobs} onLeave={onLeave} />
      </div>
    </div>
  );
}

function RowActions({ job, jobs, onLeave }: { job: QueueJob; jobs: QueueJob[]; onLeave: (next: string | null) => void }) {
  const finished = isFinished(job);
  const mover = (dir: -1 | 1) => {
    const why = moveWhy(jobs, job.id, dir);
    return (
      <Why reason={why}>
        <Tooltip label={<>{dir < 0 ? "Move up" : "Move down"} <Kbd>Shift</Kbd> <Kbd>{dir < 0 ? "↑" : "↓"}</Kbd></>}>
          <Button size="icon-sm" variant="ghost" aria-label={dir < 0 ? "Move up" : "Move down"} disabled={!!why} onClick={() => move(jobs, job.id, dir)}>
            {dir < 0 ? <ArrowUp /> : <ArrowDown />}
          </Button>
        </Tooltip>
      </Why>
    );
  };
  return (
    <>
      {job.state === "waiting" && (
        <>
          {mover(-1)}
          {mover(1)}
        </>
      )}
      {canRetry(job) && (
        <Tooltip label={<>Retry <Kbd>R</Kbd></>}>
          <Button size="icon-sm" variant="ghost" aria-label="Retry" onClick={() => retry(job)}>
            <RotateCcw />
          </Button>
        </Tooltip>
      )}
      {job.state === "done" && outputs(job).length === 1 && <FileActions output={outputs(job)[0]} />}
      {job.state === "done" && outputs(job).length > 1 && <ManyFiles paths={outputs(job)} />}
      <Tooltip label={<>{finished ? "Remove" : "Cancel"} <Kbd>Delete</Kbd></>}>
        <Button size="icon-sm" variant="ghost" aria-label={finished ? "Remove" : "Cancel"} onClick={() => onLeave(dismiss(jobs, job))}>
          <X />
        </Button>
      </Tooltip>
    </>
  );
}

/** Copy all, show and open for a job that made several files. */
function ManyFiles({ paths }: { paths: string[] }) {
  return (
    <>
      <Tooltip label="Copy files">
        <Button size="icon-sm" variant="ghost" aria-label="Copy files" onClick={run(() => api.copyFiles(paths), "Copied files to clipboard")}>
          <Clipboard />
        </Button>
      </Tooltip>
      <Tooltip label="Show in folder">
        <Button size="icon-sm" variant="ghost" aria-label="Show in folder" onClick={run(() => api.reveal(paths[0]))}>
          <FolderOpen />
        </Button>
      </Tooltip>
      <Tooltip label="Open">
        <Button size="icon-sm" variant="ghost" aria-label="Open" onClick={run(() => api.openPath(paths[0]))}>
          <ExternalLink />
        </Button>
      </Tooltip>
    </>
  );
}
