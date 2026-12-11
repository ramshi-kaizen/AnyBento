import type { OperationDescriptor } from "../lib/types";
import { iconFor } from "../lib/icons";
import { cn } from "../lib/utils";

interface Props {
  op: OperationDescriptor;
  selected: boolean;
  onSelect: () => void;
}

/// One tile in the tool list. Tones follow the design reference:
/// primary tiles are orange with a dark icon circle, accent icons are blue,
/// and neutral icons are white.
export function OperationTile({ op, selected, onSelect }: Props) {
  const Icon = iconFor(op.icon);
  const primary = op.tone === "primary";
  const circle = {
    primary: "bg-dark text-white",
    accent: "bg-blue text-white",
    neutral: "bg-light text-dark",
  }[op.tone];

  return (
    <button
      type="button"
      onClick={onSelect}
      aria-pressed={selected}
      className={cn(
        "flex min-h-[104px] flex-col justify-between rounded-xl p-3 text-left text-sm font-medium transition hover:brightness-110 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent",
        primary ? "bg-accent text-white" : "bg-tile text-fg",
        selected && "ring-2 ring-fg",
      )}
    >
      <span className={cn("flex h-10 w-10 items-center justify-center rounded-full", circle)}>
        <Icon size={20} strokeWidth={2} aria-hidden="true" />
      </span>
      <span className="leading-snug">{op.label}</span>
    </button>
  );
}
