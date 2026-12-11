import type { OperationGroup } from "../lib/groups";
import { OperationTile } from "./OperationTile";

interface Props {
  groups: OperationGroup[];
  onOpen: (opId: string) => void;
}

/// The tool list: one heading per group, then a two-column grid of tiles.
export function ToolList({ groups, onOpen }: Props) {
  return (
    <>
      {groups.map((group) => (
        <section key={group.name} className="mb-8" aria-label={group.name}>
          <h2 className="mb-3 text-base font-semibold text-fg">{group.name}</h2>
          <div className="grid grid-cols-2 gap-3">
            {group.operations.map((op) => (
              <OperationTile key={op.id} op={op} selected={false} onSelect={() => onOpen(op.id)} />
            ))}
          </div>
        </section>
      ))}
    </>
  );
}
