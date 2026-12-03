import { RectangleHorizontal, RotateCcw } from "lucide-react";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger } from "@/components/ui/select";
import { Segmented } from "@/components/ui/tabs";
import { Why } from "@/components/ui/tooltip";
import type { Effects } from "@/lib/api";
import { ASPECTS, parseAspect } from "@/lib/export-prefs";
import { clampFrame, FRAME_DEFAULT, type Frame, isCentred, MAX_ZOOM, roundFrame } from "@/lib/frame";

/** A shape that is not one of the presets. */
const CUSTOM_START = "3:2";
const isCustom = (a: string | null) => a != null && !ASPECTS.includes(a);

/** Trigger text: Source, 16:9, 2.39:1 (and · blur when the picture is kept whole). */
export function aspectText(aspect: string | null, fill: Effects["fill"]): string {
  if (aspect == null) return "Source";
  return fill === "blur" ? `${aspect} · blur` : aspect;
}

/** The shape picker: Source, the presets, Custom. `reason` greys it out and says why. */
export function AspectSelect({
  aspect,
  fill,
  onAspect,
  reason,
  className,
  compact,
}: {
  aspect: string | null;
  fill: Effects["fill"];
  onAspect: (a: string | null) => void;
  reason: string | null;
  className?: string;
  compact?: boolean;
}) {
  const value = aspect == null ? "source" : isCustom(aspect) ? "custom" : aspect;
  return (
    <Why reason={reason} className={className}>
      <Select value={value} onValueChange={(v) => onAspect(v === "source" ? null : v === "custom" ? (isCustom(aspect) ? aspect : CUSTOM_START) : v)} disabled={!!reason}>
        <SelectTrigger icon={RectangleHorizontal} compact={compact} aria-label="Aspect ratio">
          <span className="truncate tabular">{aspectText(aspect, fill)}</span>
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="source">Source</SelectItem>
          {ASPECTS.map((a) => (
            <SelectItem key={a} value={a}>
              {a}
            </SelectItem>
          ))}
          <SelectItem value="custom">Custom</SelectItem>
        </SelectContent>
      </Select>
    </Why>
  );
}

/** Width and height of a custom shape. Applied on Enter or when a field loses focus; a shape outside 4:1 to 1:4 snaps back. */
export function AspectCustom({ aspect, onAspect, reason }: { aspect: string; onAspect: (a: string) => void; reason: string | null }) {
  const parts = (a: string) => a.split(":");
  const [w, setW] = useState(parts(aspect)[0] ?? "");
  const [h, setH] = useState(parts(aspect)[1] ?? "");
  useEffect(() => {
    const [a, b] = parts(aspect);
    setW(a ?? "");
    setH(b ?? "");
  }, [aspect]);
  const commit = () => {
    const next = `${Number(w.replace(",", "."))}:${Number(h.replace(",", "."))}`;
    if (parseAspect(next)) onAspect(next);
    else {
      const [a, b] = parts(aspect);
      setW(a ?? "");
      setH(b ?? "");
    }
  };
  const key = (e: React.KeyboardEvent<HTMLInputElement>) => e.key === "Enter" && commit();
  return (
    <div className="flex items-center gap-1">
      <Input className="w-14 shrink-0 tabular" inputMode="decimal" aria-label="Aspect width" disabled={!!reason} value={w} onChange={(e) => setW(e.target.value)} onBlur={commit} onKeyDown={key} />
      <span className="text-xs text-fg-faint">:</span>
      <Input className="w-14 shrink-0 tabular" inputMode="decimal" aria-label="Aspect height" disabled={!!reason} value={h} onChange={(e) => setH(e.target.value)} onBlur={commit} onKeyDown={key} />
    </div>
  );
}

/** Crop: cut to the shape. Blur: the whole picture over a blurred copy of itself. */
export function FillSegmented({ fill, onFill, reason, className }: { fill: Effects["fill"]; onFill: (f: Effects["fill"]) => void; reason: string | null; className?: string }) {
  return (
    <Why reason={reason} className={className}>
      <Segmented
        value={fill}
        onValueChange={onFill}
        disabled={!!reason}
        options={[
          { value: "crop", label: "Crop" },
          { value: "blur", label: "Blur" },
        ]}
      />
    </Why>
  );
}

/** A percentage, applied on Enter or when the field loses focus; a value out of range snaps back. */
function PercentInput({ label, value, min, max, onChange, disabled }: { label: string; value: number; min: number; max: number; onChange: (v: number) => void; disabled: boolean }) {
  const shown = String(Math.round(value * 100));
  const [text, setText] = useState(shown);
  useEffect(() => setText(shown), [shown]);
  const commit = () => {
    const n = Number.parseFloat(text.replace(",", "."));
    if (Number.isFinite(n) && n >= min && n <= max) onChange(n / 100);
    else setText(shown);
  };
  return (
    <label className="flex items-center gap-1 text-xs text-fg-faint">
      {label}
      <Input
        className="w-16 shrink-0 tabular"
        inputMode="decimal"
        aria-label={`Frame ${label}`}
        disabled={disabled}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => e.key === "Enter" && commit()}
      />
      <span>%</span>
    </label>
  );
}

/** Where the crop sits: X and Y from the top-left, Zoom, and back to centred. */
export function FrameControls({ frame, onFrame, reason }: { frame: Frame; onFrame: (f: Frame) => void; reason: string | null }) {
  const set = (patch: Partial<Frame>) => onFrame(roundFrame(clampFrame({ ...frame, ...patch })));
  return (
    <Why reason={reason} className="self-start">
      <div className="flex items-center gap-2">
        <PercentInput label="X" value={frame.x} min={0} max={100} disabled={!!reason} onChange={(x) => set({ x })} />
        <PercentInput label="Y" value={frame.y} min={0} max={100} disabled={!!reason} onChange={(y) => set({ y })} />
        <PercentInput label="Zoom" value={frame.zoom} min={100} max={MAX_ZOOM * 100} disabled={!!reason} onChange={(zoom) => set({ zoom })} />
        <Button variant="ghost" size="icon" aria-label="Reset frame" disabled={!!reason || isCentred(frame)} onClick={() => onFrame(FRAME_DEFAULT)}>
          <RotateCcw />
        </Button>
      </div>
    </Why>
  );
}
