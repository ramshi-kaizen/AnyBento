import type { JobView } from "../lib/jobs";
import { fileName } from "../lib/groups";
import { Button } from "./ui/button";

interface Props {
  jobs: JobView[];
  onCancel: (jobId: number) => void;
  onDismiss: (jobId: number) => void;
}

const STATUS_TEXT: Record<JobView["status"], string> = {
  running: "Running",
  finished: "Done",
  failed: "Failed",
  cancelled: "Cancelled",
};

/// Progress for every job started in this session, newest first.
export function JobList({ jobs, onCancel, onDismiss }: Props) {
  if (jobs.length === 0) return null;
  return (
    <section aria-label="Jobs" className="mt-8 space-y-3">
      <h2 className="text-xl font-bold">Jobs</h2>
      {jobs.map((job) => (
        <article key={job.id} className="rounded-xl bg-tile p-4 ring-1 ring-cream/15">
          <div className="flex items-center justify-between gap-2">
            <span className="font-medium">{job.label}</span>
            <span className="text-xs text-cream/70">{STATUS_TEXT[job.status]}</span>
          </div>
          <div
            role="progressbar"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(job.percent)}
            className="mt-2 h-2 overflow-hidden rounded-full bg-ink"
          >
            <div className="h-full bg-lime transition-all" style={{ width: `${job.percent}%` }} />
          </div>
          <p className="mt-2 truncate text-sm text-cream/70" title={job.message}>
            {job.message}
          </p>
          {job.outputs.length > 0 && (
            <ul className="mt-2 space-y-1 text-sm">
              {job.outputs.map((path) => (
                <li key={path} className="truncate text-lime" title={path}>
                  {fileName(path)}
                </li>
              ))}
            </ul>
          )}
          {job.error && <p className="mt-2 text-sm text-danger">{job.error}</p>}
          <div className="mt-3 flex justify-end">
            {job.status === "running" ? (
              <Button variant="ghost" onClick={() => onCancel(job.id)}>
                Cancel
              </Button>
            ) : (
              <Button variant="ghost" onClick={() => onDismiss(job.id)}>
                Dismiss
              </Button>
            )}
          </div>
        </article>
      ))}
    </section>
  );
}
