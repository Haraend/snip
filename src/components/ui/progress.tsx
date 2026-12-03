import { cn } from "@/lib/utils";

/** value: 0..1, or null/undefined for indeterminate. */
export function Progress({
  value,
  tone = "accent",
  className,
}: {
  value?: number | null;
  tone?: "accent" | "success" | "danger" | "muted";
  className?: string;
}) {
  const color = { accent: "bg-accent", success: "bg-success", danger: "bg-danger", muted: "bg-fg-faint" }[tone];
  const indeterminate = value == null;
  return (
    <div
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={indeterminate ? undefined : Math.round(value * 100)}
      className={cn("relative h-1 w-full overflow-hidden rounded-full bg-line-strong", className)}
    >
      {indeterminate ? (
        <div className={cn("absolute h-full w-2/5 rounded-full animate-[indeterminate_1.2s_linear_infinite]", color)} />
      ) : (
        <div
          className={cn("h-full rounded-full transition-[width] duration-200", color)}
          style={{ width: `${Math.max(0, Math.min(1, value)) * 100}%` }}
        />
      )}
    </div>
  );
}
