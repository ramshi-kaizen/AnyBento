import type { InputHTMLAttributes } from "react";
import { cn } from "../../lib/utils";

/// shadcn/ui-style text and number input.
export function Input({ className, ...props }: InputHTMLAttributes<HTMLInputElement>) {
  return (
    <input
      className={cn(
        "h-9 w-full rounded-lg bg-ink px-3 text-sm text-cream placeholder:text-cream/40 ring-1 ring-cream/15 focus:outline-none focus:ring-2 focus:ring-lime",
        className,
      )}
      {...props}
    />
  );
}
