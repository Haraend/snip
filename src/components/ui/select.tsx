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

/** A small leading icon for a trigger. */
export function TriggerIcon({ icon: Icon }: { icon: React.ElementType }) {
  return <Icon className="size-3.5 shrink-0 text-fg-faint" aria-hidden />;
}

/** Tighter trigger for a dense bar: smaller text and padding, no chevron (the icon and the border say it is a select). */
export const compactClass = "justify-start gap-1.5 px-1.5 text-xs";

export function SelectTrigger({ className, children, icon, compact, ...props }: React.ComponentProps<typeof S.Trigger> & { icon?: React.ElementType; compact?: boolean }) {
  return (
    <S.Trigger
      className={cn(
        triggerClass,
        compact && compactClass,
        icon && !compact && "justify-start",
        className,
      )}
      {...props}
    >
      {icon && <TriggerIcon icon={icon} />}
      {children}
      {!compact && (
        <S.Icon asChild>
          <ChevronDown className={cn("size-3.5 shrink-0 text-fg-faint", icon && "ml-auto")} />
        </S.Icon>
      )}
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

/** `description` adds a second, muted line under the label (not shown in the trigger). `reason` is why the item is off: small, beside the label, cut short, in full on hover. */
export function SelectItem({
  className,
  children,
  description,
  reason,
  ...props
}: React.ComponentProps<typeof S.Item> & { description?: React.ReactNode; reason?: string | null }) {
  return (
    <S.Item
      className={cn(
        "relative flex rounded-sm pr-7 pl-2 text-sm whitespace-nowrap text-fg outline-none data-[disabled]:opacity-50 data-[highlighted]:bg-hover",
        !reason && "data-[disabled]:pointer-events-none",
        reason && "gap-3",
        description ? "min-h-7 flex-col justify-center py-1" : "h-7 items-center",
        className,
      )}
      title={reason ?? undefined}
      {...props}
    >
      <S.ItemText>{children}</S.ItemText>
      {reason && <span className="ml-auto max-w-48 min-w-0 truncate text-2xs text-fg-faint">{reason}</span>}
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
