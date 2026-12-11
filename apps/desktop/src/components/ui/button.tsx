import type { ButtonHTMLAttributes } from "react";
import { cn } from "../../lib/utils";

type Variant = "primary" | "secondary" | "light" | "dark" | "ghost";

const variants: Record<Variant, string> = {
  primary: "bg-accent text-white hover:brightness-110",
  secondary: "bg-tile text-fg ring-1 ring-line hover:bg-line",
  light: "bg-light text-dark hover:brightness-95",
  dark: "bg-page text-fg ring-1 ring-line hover:bg-line",
  ghost: "text-muted hover:text-fg hover:bg-tile",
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
        "inline-flex h-9 items-center justify-center gap-2 rounded-xl px-4 text-sm font-medium transition disabled:pointer-events-none disabled:opacity-40 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-blue",
        variants[variant],
        className,
      )}
      {...props}
    />
  );
}
