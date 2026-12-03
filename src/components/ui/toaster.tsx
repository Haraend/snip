import type * as React from "react";
import { Toaster as Sonner } from "sonner";

/** Usage: import { toast } from "sonner"; toast.success("Saved"), toast.error("Failed", { description }) */
/** `position`/`offset` default to the bottom-right corner; apps whose primary action lives there can move it. */
export function Toaster({ position = "bottom-right", offset = 16 }: Pick<React.ComponentProps<typeof Sonner>, "position" | "offset">) {
  return (
    <Sonner
      position={position}
      gap={8}
      offset={offset}
      toastOptions={{
        unstyled: true,
        classNames: {
          toast:
            "flex w-80 items-start gap-2 rounded-md border border-line-strong bg-raised p-3 text-sm text-fg shadow-pop",
          title: "font-medium",
          description: "text-xs text-fg-muted",
          icon: "mt-0.5 [&_svg]:size-4",
          success: "[&_[data-icon]]:text-success",
          error: "[&_[data-icon]]:text-danger",
          warning: "[&_[data-icon]]:text-warning",
          actionButton: "ml-auto h-6 shrink-0 rounded-md bg-accent px-2 text-xs font-medium text-accent-fg",
          cancelButton: "h-6 shrink-0 rounded-md px-2 text-xs text-fg-muted hover:bg-hover",
        },
      }}
    />
  );
}
