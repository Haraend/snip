import { Popover as P } from "radix-ui";
import type * as React from "react";
import { cn } from "@/lib/utils";

export const Popover = P.Root;
export const PopoverTrigger = P.Trigger;

export function PopoverContent({ className, sideOffset = 4, align = "end", ...props }: React.ComponentProps<typeof P.Content>) {
  return (
    <P.Portal>
      <P.Content
        sideOffset={sideOffset}
        align={align}
        className={cn("z-50 rounded-md border border-line-strong bg-raised p-1 shadow-pop outline-none animate-pop", className)}
        {...props}
      />
    </P.Portal>
  );
}
