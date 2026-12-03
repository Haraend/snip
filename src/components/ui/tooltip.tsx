import { Tooltip as T } from "radix-ui";
import type * as React from "react";
import { useState } from "react";
import { cn } from "@/lib/utils";

export const TooltipProvider = T.Provider;

/** <Tooltip label="Open folder"><Button .../></Tooltip> */
export function Tooltip({
  label,
  children,
  side = "top",
  className,
}: {
  label: React.ReactNode;
  children: React.ReactNode;
  side?: "top" | "right" | "bottom" | "left";
  className?: string;
}) {
  return (
    <T.Root>
      <T.Trigger asChild>{children}</T.Trigger>
      <T.Portal>
        <T.Content
          side={side}
          sideOffset={4}
          className={cn(
            "z-50 max-w-64 rounded-sm border border-line-strong bg-raised px-2 py-1 text-xs text-fg shadow-pop animate-fade",
            className,
          )}
        >
          {label}
        </T.Content>
      </T.Portal>
    </T.Root>
  );
}

/**
 * Wraps a control that may be disabled. A disabled element swallows pointer events and cannot take focus,
 * so while `reason` is set the wrapper takes both and shows the reason as a tooltip. Without a reason it is
 * a plain box around the control. `className` sizes the wrapper (give it the width the control had).
 */
export function Why({
  reason,
  children,
  className,
  side = "top",
}: {
  reason: React.ReactNode;
  children: React.ReactNode;
  className?: string;
  side?: "top" | "right" | "bottom" | "left";
}) {
  const [open, setOpen] = useState(false);
  return (
    <T.Root open={!!reason && open} onOpenChange={setOpen}>
      <T.Trigger asChild>
        <span tabIndex={reason ? 0 : undefined} data-why={reason ? "" : undefined} className={cn("inline-flex min-w-0 rounded-md", className)}>
          {children}
        </span>
      </T.Trigger>
      <T.Portal>
        <T.Content side={side} sideOffset={4} className="z-50 max-w-64 rounded-sm border border-line-strong bg-raised px-2 py-1 text-xs text-fg shadow-pop animate-fade">
          {reason}
        </T.Content>
      </T.Portal>
    </T.Root>
  );
}
