import { DropdownMenu as D } from "radix-ui";
import { Check, ChevronRight } from "lucide-react";
import type * as React from "react";
import { cn } from "@/lib/utils";

export const DropdownMenu = D.Root;
export const DropdownMenuTrigger = D.Trigger;
export const DropdownMenuGroup = D.Group;
export const DropdownMenuRadioGroup = D.RadioGroup;

export function DropdownMenuContent({ className, sideOffset = 4, ...props }: React.ComponentProps<typeof D.Content>) {
  return (
    <D.Portal>
      <D.Content
        sideOffset={sideOffset}
        className={cn(
          "z-50 min-w-40 overflow-hidden rounded-md border border-line-strong bg-raised p-1 shadow-pop animate-pop",
          className,
        )}
        {...props}
      />
    </D.Portal>
  );
}

const item =
  "relative flex h-7 items-center gap-2 rounded-sm px-2 text-sm text-fg outline-none data-[disabled]:pointer-events-none data-[disabled]:opacity-50 data-[highlighted]:bg-hover [&_svg]:size-3.5 [&_svg]:shrink-0 [&_svg]:text-fg-muted";

export function DropdownMenuItem({
  className,
  danger,
  ...props
}: React.ComponentProps<typeof D.Item> & { danger?: boolean }) {
  return (
    <D.Item
      className={cn(item, danger && "text-danger data-[highlighted]:bg-danger-subtle [&_svg]:text-danger", className)}
      {...props}
    />
  );
}

export function DropdownMenuCheckboxItem({
  className,
  children,
  ...props
}: React.ComponentProps<typeof D.CheckboxItem>) {
  return (
    <D.CheckboxItem className={cn(item, "pr-7", className)} {...props}>
      {children}
      <D.ItemIndicator className="absolute right-2 flex">
        <Check />
      </D.ItemIndicator>
    </D.CheckboxItem>
  );
}

/** A checkbox row with a visible box on the left. Pair with `onSelect={(e) => e.preventDefault()}` to keep the menu open while ticking. */
export function DropdownMenuTickItem({ className, children, checked, ...props }: React.ComponentProps<typeof D.CheckboxItem>) {
  return (
    <D.CheckboxItem checked={checked} className={cn(item, "min-h-7", className)} {...props}>
      <span
        className={cn(
          "flex size-4 shrink-0 items-center justify-center rounded-sm border",
          checked ? "border-accent bg-accent" : "border-line-strong bg-raised",
        )}
      >
        {checked && <Check className="size-3 text-accent-fg!" strokeWidth={3} />}
      </span>
      {children}
    </D.CheckboxItem>
  );
}

/** One of a group of choices; `reason` (why it is off) sits beside the label, cut short, in full on hover. */
export function DropdownMenuRadioItem({ className, children, reason, ...props }: React.ComponentProps<typeof D.RadioItem> & { reason?: string | null }) {
  return (
    <D.RadioItem className={cn(item, "pr-7 whitespace-nowrap", reason && "data-[disabled]:pointer-events-auto", className)} title={reason ?? undefined} {...props}>
      <span>{children}</span>
      {reason && <span className="ml-auto min-w-0 truncate text-2xs text-fg-faint">{reason}</span>}
      <D.ItemIndicator className="absolute top-2 right-2 flex">
        <Check />
      </D.ItemIndicator>
    </D.RadioItem>
  );
}

export function DropdownMenuLabel({ className, ...props }: React.ComponentProps<typeof D.Label>) {
  return <D.Label className={cn("px-2 py-1 text-2xs font-medium text-fg-faint", className)} {...props} />;
}

export function DropdownMenuSeparator({ className, ...props }: React.ComponentProps<typeof D.Separator>) {
  return <D.Separator className={cn("-mx-1 my-1 h-px bg-line", className)} {...props} />;
}

export function DropdownMenuShortcut({ className, ...props }: React.ComponentProps<"span">) {
  return <span className={cn("ml-auto pl-4 text-2xs text-fg-faint", className)} {...props} />;
}

export const DropdownMenuSub = D.Sub;

/** An item that opens a submenu to its right. */
export function DropdownMenuSubTrigger({ className, children, ...props }: React.ComponentProps<typeof D.SubTrigger>) {
  return (
    <D.SubTrigger className={cn(item, "data-[state=open]:bg-hover", className)} {...props}>
      {children}
      <ChevronRight className="ml-auto" />
    </D.SubTrigger>
  );
}

export function DropdownMenuSubContent({ className, sideOffset = 4, ...props }: React.ComponentProps<typeof D.SubContent>) {
  return (
    <D.Portal>
      <D.SubContent
        sideOffset={sideOffset}
        className={cn("z-50 min-w-40 overflow-hidden rounded-md border border-line-strong bg-raised p-1 shadow-pop animate-pop", className)}
        {...props}
      />
    </D.Portal>
  );
}
