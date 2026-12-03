import { Progress } from "@/components/ui/progress";
import type { ExportProgress } from "@/lib/api";
import { cn, formatEta } from "@/lib/utils";

/** Stage, file count, bar, percent, speed and time left of a running job; fills the row it is in. `compact` drops the speed and narrows the stage. */
export function JobProgress({ progress: p, compact }: { progress: ExportProgress | null; compact?: boolean }) {
  return (
    <>
      <span className={cn("shrink-0 truncate text-xs text-fg", compact ? "hidden w-24 @xl:block" : "w-36")} title={p?.stage}>
        {p?.stage ?? "Starting"}
      </span>
      {p && p.items > 1 && <span className="shrink-0 text-xs text-fg tabular">{`${p.item} / ${p.items}`}</span>}
      <Progress value={p ? p.percent : null} className="min-w-8 flex-1" />
      <span className="w-10 shrink-0 text-right text-xs text-fg tabular">{p ? `${Math.floor(p.percent * 100)}%` : ""}</span>
      {!compact && <span className="hidden w-12 shrink-0 text-right text-xs text-fg-muted tabular @xl:inline">{p?.speed ? `${p.speed.toFixed(1)}×` : ""}</span>}
      <span className="hidden w-16 shrink-0 text-right text-xs text-fg-muted tabular @xl:inline">{p?.eta != null ? formatEta(p.eta) : ""}</span>
    </>
  );
}
