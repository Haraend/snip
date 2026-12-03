import type * as React from "react";
import { cn } from "@/lib/utils";

const field =
  "w-full rounded-md border border-line-strong bg-raised text-sm text-fg placeholder:text-fg-faint transition-colors hover:border-fg-faint focus:border-accent focus:outline-none disabled:pointer-events-none disabled:opacity-50";

export function Input({ className, ...props }: React.ComponentProps<"input">) {
  return (
    <input
      spellCheck={false}
      autoComplete="off"
      className={cn(field, "h-7 px-2", className)}
      {...props}
    />
  );
}

export function Textarea({ className, ...props }: React.ComponentProps<"textarea">) {
  return (
    <textarea spellCheck={false} className={cn(field, "min-h-16 resize-none px-2 py-1", className)} {...props} />
  );
}

/** Input with a leading icon and optional trailing slot. */
export function InputGroup({
  icon,
  trailing,
  className,
  inputClassName,
  ...props
}: React.ComponentProps<"input"> & {
  icon?: React.ReactNode;
  trailing?: React.ReactNode;
  inputClassName?: string;
}) {
  return (
    <div className={cn("relative flex items-center", className)}>
      {icon && (
        <span className="pointer-events-none absolute left-2 flex text-fg-faint [&_svg]:size-3.5">{icon}</span>
      )}
      <Input className={cn(icon && "pl-7", trailing && "pr-8", inputClassName)} {...props} />
      {trailing && <span className="absolute right-0.5 flex items-center">{trailing}</span>}
    </div>
  );
}
