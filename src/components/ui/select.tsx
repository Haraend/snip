import { Select as S } from "radix-ui";
import { Check, ChevronDown } from "lucide-react";
import type * as React from "react";
import { cn } from "@/lib/utils";

export const Select = S.Root;
export const SelectGroup = S.Group;
export const SelectValue = S.Value;

/** Shared with other controls that open a menu and should look like a select. */
export const triggerClass =
  "flex h-7 w-full items-center justify-between gap-2 rounded-md border border-line-strong bg-raised px-2 text-sm text-fg transition-colors hover:border-fg-faint disabled:pointer-events-none disabled:opacity-50 data-[placeholder]:text-fg-faint [&>span]:truncate";

export function SelectTrigger({ className, children, ...props }: React.ComponentProps<typeof S.Trigger>) {
  return (
    <S.Trigger
      className={cn(
        triggerClass,
        className,
      )}
      {...props}
    >
      {children}
      <S.Icon asChild>
        <ChevronDown className="size-3.5 shrink-0 text-fg-faint" />
      </S.Icon>
    </S.Trigger>
  );
}

export function SelectContent({ className, children, ...props }: React.ComponentProps<typeof S.Content>) {
  return (
    <S.Portal>
      <S.Content
        position="popper"
        sideOffset={4}
        className={cn(
          "z-50 max-h-(--radix-select-content-available-height) min-w-(--radix-select-trigger-width) overflow-hidden rounded-md border border-line-strong bg-raised shadow-pop animate-pop",
          className,
        )}
        {...props}
      >
        <S.Viewport className="p-1">{children}</S.Viewport>
      </S.Content>
    </S.Portal>
  );
}

export function SelectLabel({ className, ...props }: React.ComponentProps<typeof S.Label>) {
  return <S.Label className={cn("px-2 py-1 text-2xs font-medium text-fg-faint", className)} {...props} />;
}

/** `description` adds a second, muted line under the label (not shown in the trigger). */
export function SelectItem({
  className,
  children,
  description,
  ...props
}: React.ComponentProps<typeof S.Item> & { description?: React.ReactNode }) {
  return (
    <S.Item
      className={cn(
        "relative flex rounded-sm pr-7 pl-2 text-sm text-fg outline-none data-[disabled]:pointer-events-none data-[disabled]:opacity-50 data-[highlighted]:bg-hover",
        description ? "min-h-7 flex-col justify-center py-1" : "h-7 items-center",
        className,
      )}
      {...props}
    >
      <S.ItemText>{children}</S.ItemText>
      {description && <span className="max-w-72 text-2xs text-fg-faint">{description}</span>}
      <S.ItemIndicator className="absolute right-2 flex">
        <Check className="size-3.5 text-fg-muted" />
      </S.ItemIndicator>
    </S.Item>
  );
}

export function SelectSeparator({ className, ...props }: React.ComponentProps<typeof S.Separator>) {
  return <S.Separator className={cn("-mx-1 my-1 h-px bg-line", className)} {...props} />;
}
