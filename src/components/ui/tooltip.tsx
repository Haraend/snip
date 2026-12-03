import { Tooltip as T } from "radix-ui";
import type * as React from "react";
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
