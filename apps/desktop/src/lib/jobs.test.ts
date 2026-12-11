import { describe, expect, it } from "vitest";
import { applyEvent } from "./jobs";

describe("applyEvent", () => {
  it("creates a job from an event that arrives before start_job returns", () => {
    const jobs = applyEvent([], { event: "progress", job_id: 7, percent: 40, stage: "encode", message: "x" }, {
      opId: "video.compress",
      label: "Compress",
    });
    expect(jobs[0]).toMatchObject({ id: 7, opId: "video.compress", label: "Compress", percent: 40, status: "running" });
  });

  it("marks a job finished with its outputs", () => {
    let jobs = applyEvent([], { event: "started", job_id: 1, operation: "audio.convert" });
    jobs = applyEvent(jobs, { event: "finished", job_id: 1, outputs: ["/a/b.mp3"] });
    expect(jobs[0]).toMatchObject({ status: "finished", percent: 100, outputs: ["/a/b.mp3"] });
  });
});
