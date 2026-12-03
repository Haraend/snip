import { Slider as S } from "radix-ui";
import type * as React from "react";
import { cn } from "@/lib/utils";

export function Slider({ className, ...props }: React.ComponentProps<typeof S.Root>) {
  const count = (props.value ?? props.defaultValue ?? [0]).length;
  return (
    <S.Root
      className={cn("relative flex h-4 w-full touch-none items-center data-[disabled]:opacity-50", className)}
      {...props}
    >
      <S.Track className="relative h-1 grow rounded-full bg-line-strong">
        <S.Range className="absolute h-full rounded-full bg-accent" />
      </S.Track>
      {Array.from({ length: count }, (_, i) => (
        <S.Thumb
          // biome-ignore lint/suspicious/noArrayIndexKey: thumbs are positional
          key={i}
          className="block size-3 rounded-full border border-line-strong bg-white"
        />
      ))}
    </S.Root>
  );
}
