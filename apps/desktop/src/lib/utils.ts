import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";

/// shadcn/ui's class-name helper: joins classes and resolves Tailwind conflicts.
export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}
