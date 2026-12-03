import { ChevronDown } from "lucide-react";
import { DropdownMenu, DropdownMenuContent, DropdownMenuTickItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { triggerClass } from "@/components/ui/select";
import type { AudioTrack } from "@/lib/api";
import { trackLabel, trackSummary } from "@/lib/export-prefs";
import { cn } from "@/lib/utils";

/**
 * One checkbox per audio track. The menu stays open while ticking; it closes on a click outside
 * or Escape.
 */
export function AudioTracksMenu({
  tracks,
  value,
  onChange,
  disabled,
  className,
  open,
  onOpenChange,
  title,
}: {
  tracks: AudioTrack[];
  value: number[];
  onChange: (v: number[]) => void;
  disabled?: boolean;
  className?: string;
  open?: boolean;
  onOpenChange?: (v: boolean) => void;
  title?: string;
}) {
  const off = disabled || tracks.length === 0;
  return (
    <DropdownMenu open={open} onOpenChange={onOpenChange}>
      <DropdownMenuTrigger disabled={off} aria-label="Audio tracks" title={title} className={cn(triggerClass, className)}>
        <span className="truncate">{off ? "No audio" : trackSummary(tracks.length, value)}</span>
        <ChevronDown className="size-3.5 shrink-0 text-fg-faint" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="min-w-64">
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
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
