import { Blend } from "lucide-react";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Kbd } from "@/components/ui/misc";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Segmented } from "@/components/ui/tabs";
import { Tooltip } from "@/components/ui/tooltip";
import type { Transition, TransitionStyle } from "@/lib/api";
import { NOT_IN_BUILD, styleLabel, TRANSITIONS } from "@/lib/export-prefs";
import { cn } from "@/lib/utils";

/** Style, length and scope of the transition between joined pieces, in one popover. */
export function TransitionMenu({
  value,
  onChange,
  unavailable,
  blocked,
  showScope,
  compact = false,
}: {
  value: Transition;
  onChange: (t: Transition) => void;
  unavailable: string[];
  /** Why transitions cannot be used right now (stream copy): the menu is greyed and says so once. */
  blocked: string | null;
  /** Reel only: a single video's join always goes between every segment. */
  showScope: boolean;
  /** Icon only; the state is in the tooltip. */
  compact?: boolean;
}) {
  const [text, setText] = useState(String(value.seconds));
  useEffect(() => setText(String(value.seconds)), [value.seconds]);
  const commit = (v: string) => {
    const n = Number.parseFloat(v.replace(",", "."));
    if (n > 0 && n <= 10) onChange({ ...value, seconds: Math.round(n * 100) / 100 });
    else setText(String(value.seconds));
  };
  const on = value.style !== "cut" && !blocked;
  return (
    <Popover>
      <Tooltip label={blocked ?? <>Transition: {on ? `${styleLabel(value.style)} ${value.seconds} s` : "Cut"} <Kbd>Alt</Kbd> <Kbd>C</Kbd></>}>
        <PopoverTrigger asChild>
          <Button
            variant="ghost"
            size={compact ? "icon" : "sm"}
            className={cn("shrink-0 gap-1", compact ? (on ? "bg-accent-subtle text-accent hover:bg-accent-subtle hover:text-accent" : "") : cn("px-2", on ? "text-fg" : "text-fg-muted"))}
            aria-label="Transition"
          >
            <Blend />
            {!compact && <span>{blocked ? "Cut" : styleLabel(value.style)}</span>}
            {!compact && on && <span className="hidden text-fg-muted tabular @xl:inline">{value.seconds} s</span>}
          </Button>
        </PopoverTrigger>
      </Tooltip>
      <PopoverContent className="w-60" aria-label="Transition">
        <div role="radiogroup" aria-label="Style" className="flex flex-col">
          {TRANSITIONS.map((t) => {
            const missing = !blocked && t.value !== "cut" && unavailable.includes(t.value);
            const off = !!blocked || missing;
            const picked = value.style === t.value;
            return (
              <button
                key={t.value}
                type="button"
                role="radio"
                aria-checked={picked}
                disabled={off}
                title={missing ? NOT_IN_BUILD : undefined}
                className={cn(
                  "flex h-7 items-center gap-3 rounded-sm px-2 text-sm whitespace-nowrap outline-none hover:bg-hover focus-visible:bg-hover disabled:opacity-50",
                  blocked && "pointer-events-none",
                  picked ? "bg-active text-fg" : "text-fg",
                )}
                onClick={() => onChange({ ...value, style: t.value as TransitionStyle })}
              >
                <span>{t.label}</span>
                {missing && <span className="ml-auto min-w-0 truncate text-2xs text-fg-faint">{NOT_IN_BUILD}</span>}
              </button>
            );
          })}
        </div>
        {(value.style !== "cut" || showScope) && <div className="-mx-1 my-1 h-px bg-line" />}
        {value.style !== "cut" && (
          <div className={cn("flex h-7 items-center justify-between gap-2 px-2", blocked && "opacity-50")}>
            <span className="text-xs text-fg-muted">Length</span>
            <span className="flex gap-1">
              <Input
                className="h-6 w-14 px-1 text-right tabular"
                inputMode="decimal"
                aria-label="Transition length in seconds"
                value={text}
                disabled={!!blocked}
                onChange={(e) => setText(e.target.value)}
                onBlur={(e) => commit(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && commit(e.currentTarget.value)}
              />
              <span className="self-center text-xs text-fg-muted">s</span>
            </span>
          </div>
        )}
        {showScope && (
          <div className="p-1">
            <Segmented
              className="w-full"
              size="sm"
              disabled={!!blocked}
              value={value.scope}
              onValueChange={(scope) => onChange({ ...value, scope })}
              options={[
                { value: "videos", label: "Between videos" },
                { value: "all", label: "Every segment" },
              ]}
            />
          </div>
        )}
        {blocked && <div className="px-2 pt-1 pb-0.5 text-2xs text-fg-faint">{blocked}</div>}
      </PopoverContent>
    </Popover>
  );
}
