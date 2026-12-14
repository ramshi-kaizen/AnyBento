import type { OperationDescriptor, ParamValue } from "./types";

/// Order of the group headings in the design references.
export const GROUP_ORDER = ["Video", "Audio", "Documents", "Archive", "Photo", "GIF"];

export interface OperationGroup {
  name: string;
  operations: OperationDescriptor[];
}

/// Groups operations under their headings, in design order. Unknown groups
/// are appended in the order the registry lists them.
export function groupOperations(ops: OperationDescriptor[]): OperationGroup[] {
  const groups = new Map<string, OperationDescriptor[]>();
  for (const op of ops) {
    const list = groups.get(op.group) ?? [];
    list.push(op);
    groups.set(op.group, list);
  }
  const known = GROUP_ORDER.filter((name) => groups.has(name));
  const extra = [...groups.keys()].filter((name) => !GROUP_ORDER.includes(name));
  return [...known, ...extra].map((name) => ({ name, operations: groups.get(name) ?? [] }));
}

/// Starting values for an operation's options form.
export function defaultValues(op: OperationDescriptor): Record<string, ParamValue> {
  const values: Record<string, ParamValue> = {};
  for (const param of op.params) {
    if (param.kind.type === "heading") continue;
    values[param.key] = param.kind.default;
  }
  return values;
}

/// Converts form values to the JSON the backend expects. Numbers stay numbers.
export function requestParams(
  op: OperationDescriptor,
  values: Record<string, ParamValue>,
): Record<string, ParamValue> {
  const out: Record<string, ParamValue> = {};
  for (const param of op.params) {
    if (param.kind.type === "heading") continue;
    const raw = values[param.key] ?? param.kind.default;
    switch (param.kind.type) {
      case "number":
      case "slider":
        out[param.key] = Number(raw);
        break;
      case "toggle":
        out[param.key] = raw === true || raw === "true";
        break;
      default:
        out[param.key] = String(raw);
    }
  }
  return out;
}

/// Parameters to show now: those with no condition, or whose condition holds.
export function visibleParams(
  op: OperationDescriptor,
  values: Record<string, ParamValue>,
): OperationDescriptor["params"] {
  return op.params.filter((param) => {
    return param.visible_when.every((c) => String(values[c.key]) === c.value);
  });
}

export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}
