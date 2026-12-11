import { describe, expect, it } from "vitest";
import { defaultValues, groupOperations, requestParams } from "./groups";
import type { OperationDescriptor } from "./types";

const op = (id: string, group: string, extra: Partial<OperationDescriptor> = {}): OperationDescriptor => ({
  id,
  label: id,
  group,
  icon: "box",
  tone: "neutral",
  input: { label: "Files", extensions: [], multiple: false },
  params: [],
  ...extra,
});

describe("groupOperations", () => {
  it("orders groups as in the design, regardless of registry order", () => {
    const groups = groupOperations([
      op("a", "GIF"),
      op("b", "Video"),
      op("c", "Archive"),
      op("d", "Audio"),
      op("e", "PDF"),
      op("f", "Photo"),
    ]);
    expect(groups.map((g) => g.name)).toEqual(["Video", "Audio", "PDF", "Archive", "Photo", "GIF"]);
  });

  it("keeps operations inside their group in registry order", () => {
    const groups = groupOperations([op("v1", "Video"), op("p1", "Photo"), op("v2", "Video")]);
    expect(groups[0].operations.map((o) => o.id)).toEqual(["v1", "v2"]);
  });

  it("appends unknown groups at the end", () => {
    const groups = groupOperations([op("x", "Docs"), op("v", "Video")]);
    expect(groups.map((g) => g.name)).toEqual(["Video", "Docs"]);
  });
});

describe("form values", () => {
  const withParams = op("p", "Video", {
    params: [
      { key: "crf", label: "CRF", kind: { type: "number", default: 28, min: 18, max: 35, step: 1 } },
      { key: "start", label: "Start", kind: { type: "text", default: "00:00:00", placeholder: "" } },
    ],
  });

  it("starts from each parameter's default", () => {
    expect(defaultValues(withParams)).toEqual({ crf: 28, start: "00:00:00" });
  });

  it("sends sliders as numbers and checkboxes as booleans", () => {
    const audio = op("a", "Audio", {
      params: [
        { key: "volume", label: "Volume", kind: { type: "slider", default: 100, min: 0, max: 200, step: 1, help: "" } },
        { key: "reverse", label: "Reverse", kind: { type: "toggle", default: false, help: "" } },
      ],
    });
    expect(defaultValues(audio)).toEqual({ volume: 100, reverse: false });
    expect(requestParams(audio, { volume: "50", reverse: true })).toEqual({ volume: 50, reverse: true });
  });

  it("sends numbers as numbers and text as text", () => {
    expect(requestParams(withParams, { crf: "30", start: "00:00:05" })).toEqual({
      crf: 30,
      start: "00:00:05",
    });
  });
});
