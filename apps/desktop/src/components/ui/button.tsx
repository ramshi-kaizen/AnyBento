import type { ButtonHTMLAttributes } from "react";
import { cn } from "../../lib/utils";

type Variant = "primary" | "secondary" | "ghost";

const variants: Record<Variant, string> = {
  primary: "bg-lime text-ink hover:brightness-110",
  secondary: "bg-tile text-cream hover:bg-tile/80 ring-1 ring-cream/15",
  ghost: "text-cream/80 hover:text-cream hover:bg-cream/10",
};

/// shadcn/ui-style button, styled to the ANYBENTO palette.
export function Button({
  variant = "secondary",
  className,
  type = "button",
  ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant }) {
  return (
    <button
      type={type}
      className={cn(
        "inline-flex h-9 items-center justify-center gap-2 rounded-lg px-3 text-sm font-medium transition disabled:pointer-events-none disabled:opacity-40 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-lime",
        variants[variant],
        className,
      )}
      {...props}
    />
  );
}
