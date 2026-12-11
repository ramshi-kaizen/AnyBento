import type { InputHTMLAttributes } from "react";
import { cn } from "../../lib/utils";

/// shadcn/ui-style text and number input.
export function Input({ className, ...props }: InputHTMLAttributes<HTMLInputElement>) {
  return (
    <input
      className={cn(
        "h-9 w-full rounded-lg bg-page px-3 text-sm text-fg ring-1 ring-line placeholder:text-muted focus:outline-none focus:ring-2 focus:ring-accent",
        className,
      )}
      {...props}
    />
  );
}
