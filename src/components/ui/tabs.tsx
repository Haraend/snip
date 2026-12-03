import { Tabs as T, ToggleGroup as G } from "radix-ui";
import type * as React from "react";
import { Why } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

export const Tabs = T.Root;

/** Underline tabs, for switching views inside a page. */
export function TabsList({ className, ...props }: React.ComponentProps<typeof T.List>) {
  return <T.List className={cn("flex h-9 items-end gap-4 border-b border-line", className)} {...props} />;
}

export function TabsTrigger({ className, ...props }: React.ComponentProps<typeof T.Trigger>) {
  return (
    <T.Trigger
      className={cn(
        "-mb-px flex h-9 items-center gap-1 border-b-2 border-transparent text-sm font-medium text-fg-muted transition-colors hover:text-fg data-[state=active]:border-accent data-[state=active]:text-fg",
        className,
      )}
      {...props}
    />
  );
}

export const TabsContent = T.Content;

/** Segmented control, for picking one of 2-5 short options. */
export function Segmented<V extends string>({
  value,
  onValueChange,
  options,
  className,
  size = "md",
  disabled,
}: {
  value: V;
  onValueChange: (v: V) => void;
  /** `why` is shown as a tooltip while the option is disabled. */
  options: { value: V; label: React.ReactNode; disabled?: boolean; why?: string | null }[];
  className?: string;
  size?: "sm" | "md";
  /** Every option off (wrap in `Why` to say why). */
  disabled?: boolean;
}) {
  return (
    <G.Root
      type="single"
      value={value}
      disabled={disabled}
      onValueChange={(v) => v && onValueChange(v as V)}
      className={cn("inline-flex rounded-md border border-line-strong bg-app p-0.5", className)}
    >
      {options.map((o) => {
        const item = (
        <G.Item
          key={o.value}
          value={o.value}
          disabled={o.disabled}
          className={cn(
            "flex flex-1 items-center justify-center gap-1 rounded-sm px-2 font-medium whitespace-nowrap text-fg-muted transition-colors hover:text-fg disabled:pointer-events-none disabled:opacity-50 data-[state=on]:bg-active data-[state=on]:text-fg [&_svg]:size-3.5",
            size === "md" ? "h-6 text-xs" : "h-5 text-2xs",
          )}
        >
          {o.label}
        </G.Item>
        );
        return o.disabled && o.why ? (
          <Why key={o.value} reason={o.why} className="flex-1">
            {item}
          </Why>
        ) : (
          item
        );
      })}
    </G.Root>
  );
}
