import { ChevronDown, Volume2 } from "lucide-react";
import { DropdownMenu, DropdownMenuContent, DropdownMenuRadioGroup, DropdownMenuRadioItem, DropdownMenuSeparator, DropdownMenuTickItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { compactClass, TriggerIcon, triggerClass } from "@/components/ui/select";
import { Why } from "@/components/ui/tooltip";
import type { AudioMode, AudioTrack, Format } from "@/lib/api";
import { tickedCount, trackLabel, trackSummary } from "@/lib/export-prefs";
import { separateWhy } from "@/lib/reasons";
import { cn } from "@/lib/utils";

export const MODE_LABEL: Record<AudioMode, string> = { mix: "Mix into one", separate: "Separate tracks" };

/**
 * One checkbox per audio track; with two or more ticked, a choice at the bottom between mixing them into
 * one track and keeping each. With several tracks, "All tracks" on top ticks or clears them all. The menu stays open while ticking; it closes on a click outside or Escape.
 * `reason` greys the trigger out and says why; `note` is shown under the mode choice.
 */
export function AudioTracksMenu({
  tracks,
  value,
  onChange,
  mode,
  onMode,
  format,
  shownMode,
  note,
  reason,
  className,
  compact,
  open,
  onOpenChange,
}: {
  tracks: AudioTrack[];
  value: number[];
  onChange: (v: number[]) => void;
  mode: AudioMode;
  onMode: (m: AudioMode) => void;
  format: Format;
  /** The mode the output will really have, for the trigger text (differs when separate cannot be kept). */
  shownMode?: AudioMode;
  note?: string | null;
  reason: string | null;
  className?: string;
  compact?: boolean;
  open?: boolean;
  onOpenChange?: (v: boolean) => void;
}) {
  const ticked = tickedCount(tracks.length, value);
  const several = ticked >= 2;
  const all = ticked === tracks.length;
  const noSeparate = separateWhy(format);
  return (
    <Why reason={reason} className={className}>
      <DropdownMenu open={open} onOpenChange={onOpenChange}>
        <DropdownMenuTrigger disabled={!!reason} aria-label="Audio tracks" className={cn(triggerClass, compact && compactClass)}>
          <TriggerIcon icon={Volume2} />
          <span className="truncate">{reason ? "No audio" : trackSummary(tracks.length, value, shownMode ?? mode, compact)}</span>
          {!compact && <ChevronDown className="size-3.5 shrink-0 text-fg-faint" />}
        </DropdownMenuTrigger>
        <DropdownMenuContent align="start" className="min-w-64">
          {tracks.length > 1 && (
            <>
              <DropdownMenuTickItem checked={all} onSelect={(e) => e.preventDefault()} onCheckedChange={() => onChange(all ? [] : tracks.map((_, i) => i))}>
                All tracks
              </DropdownMenuTickItem>
              <DropdownMenuSeparator />
            </>
          )}
          {tracks.map((t, i) => (
            <DropdownMenuTickItem
              // biome-ignore lint/suspicious/noArrayIndexKey: tracks are positional
              key={i}
              checked={value.includes(i)}
              onSelect={(e) => e.preventDefault()}
              onCheckedChange={(on) => onChange(on ? [...value, i].sort((a, b) => a - b) : value.filter((x) => x !== i))}
            >
              <span className="truncate">{trackLabel(t, i)}</span>
            </DropdownMenuTickItem>
          ))}
          {several && (
            <>
              <DropdownMenuSeparator />
              <DropdownMenuRadioGroup value={mode} onValueChange={(m) => onMode(m as AudioMode)}>
                <DropdownMenuRadioItem value="mix" onSelect={(e) => e.preventDefault()}>
                  {MODE_LABEL.mix}
                </DropdownMenuRadioItem>
                <DropdownMenuRadioItem value="separate" disabled={!!noSeparate} description={noSeparate} onSelect={(e) => e.preventDefault()}>
                  {MODE_LABEL.separate}
                </DropdownMenuRadioItem>
              </DropdownMenuRadioGroup>
              {note && !noSeparate && <div className="px-2 pb-1 text-2xs text-fg-faint">{note}</div>}
            </>
          )}
        </DropdownMenuContent>
      </DropdownMenu>
    </Why>
  );
}
