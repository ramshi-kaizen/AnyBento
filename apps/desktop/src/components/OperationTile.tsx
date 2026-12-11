import type { OperationDescriptor } from "../lib/types";
import { iconFor } from "../lib/icons";
import { cn } from "../lib/utils";

interface Props {
  op: OperationDescriptor;
  selected: boolean;
  onSelect: () => void;
}

/// One tile in the tool panel. Colours follow the design references:
/// primary tiles are lime, accent icons are yellow, neutral icons are cream.
export function OperationTile({ op, selected, onSelect }: Props) {
  const Icon = iconFor(op.icon);
  const primary = op.tone === "primary";
  const circle = {
    primary: "bg-ink text-lime",
    accent: "bg-yellow text-ink",
    neutral: "bg-cream text-ink",
  }[op.tone];

  return (
    <button
      type="button"
      onClick={onSelect}
      aria-pressed={selected}
      className={cn(
        "flex min-h-[104px] flex-col justify-between rounded-xl p-3 text-left text-sm transition hover:brightness-110 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-lime",
        primary ? "bg-lime text-ink" : "bg-tile text-cream",
        selected && "ring-2 ring-cream",
      )}
    >
      <span className={cn("flex h-10 w-10 items-center justify-center rounded-full", circle)}>
        <Icon size={20} strokeWidth={2} aria-hidden="true" />
      </span>
      <span className="leading-snug">{op.label}</span>
    </button>
  );
}
