import { Tabs as T, ToggleGroup as G } from "radix-ui";
import type * as React from "react";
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
}: {
  value: V;
  onValueChange: (v: V) => void;
  options: { value: V; label: React.ReactNode; disabled?: boolean }[];
  className?: string;
  size?: "sm" | "md";
}) {
  return (
    <G.Root
      type="single"
      value={value}
      onValueChange={(v) => v && onValueChange(v as V)}
      className={cn("inline-flex rounded-md border border-line-strong bg-app p-0.5", className)}
    >
      {options.map((o) => (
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
      ))}
    </G.Root>
  );
}
