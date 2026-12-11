import type { JobEvent } from "./types";

export type JobStatus = "running" | "finished" | "failed" | "cancelled";

export interface JobView {
  id: number;
  opId: string;
  label: string;
  status: JobStatus;
  percent: number;
  message: string;
  outputs: string[];
  error: string | null;
}

export interface JobMeta {
  opId: string;
  label: string;
}

export function newJob(id: number, meta: JobMeta): JobView {
  return {
    id,
    opId: meta.opId,
    label: meta.label,
    status: "running",
    percent: 0,
    message: "Starting",
    outputs: [],
    error: null,
  };
}

/// Applies one backend event to the job list. Events can arrive before the
/// `start_job` call returns, so an unknown job id creates the entry.
export function applyEvent(jobs: JobView[], event: JobEvent, meta: JobMeta = { opId: "", label: "Job" }): JobView[] {
  const existing = jobs.find((job) => job.id === event.job_id);
  const current = existing ?? newJob(event.job_id, meta);
  let next: JobView;
  switch (event.event) {
    case "started":
      next = current;
      break;
    case "progress":
      next = { ...current, percent: event.percent, message: event.message };
      break;
    case "finished":
      next = { ...current, status: "finished", percent: 100, message: "Finished", outputs: event.outputs };
      break;
    case "failed":
      next = { ...current, status: "failed", error: event.error, message: "Could not finish" };
      break;
    case "cancelled":
      next = { ...current, status: "cancelled", message: "Cancelled" };
      break;
  }
  return existing ? jobs.map((job) => (job.id === event.job_id ? next : job)) : [next, ...jobs];
}
