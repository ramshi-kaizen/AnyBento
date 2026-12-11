import { useEffect, useMemo, useRef, useState } from "react";
import { applyEvent, newJob, type JobMeta, type JobView } from "./lib/jobs";
import { cancelJob, listOperations, onJobEvent, pickFolder, pickInputs, startJob } from "./lib/api";
import { defaultValues, groupOperations, requestParams } from "./lib/groups";
import type { OperationDescriptor, ParamValue } from "./lib/types";
import { OperationTile } from "./components/OperationTile";
import { JobList } from "./components/JobList";
import { ToolPage } from "./components/ToolPage";

/// The app has two screens: the tool list, and one settings page per tool.
type Route = { name: "home" } | { name: "tool"; opId: string };

interface Draft {
  inputs: string[];
  outputDir: string | null;
  values: Record<string, ParamValue>;
  error: string | null;
}

function emptyDraft(op: OperationDescriptor): Draft {
  return { inputs: [], outputDir: null, values: defaultValues(op), error: null };
}

export default function App() {
  const [ops, setOps] = useState<OperationDescriptor[]>([]);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [route, setRoute] = useState<Route>({ name: "home" });
  const [drafts, setDrafts] = useState<Record<string, Draft>>({});
  const [jobs, setJobs] = useState<JobView[]>([]);
  const jobMeta = useRef(new Map<number, JobMeta>());

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let active = true;

    listOperations()
      .then((list) => active && setOps(list))
      .catch((e) => active && setLoadError(String(e)));

    onJobEvent((event) => {
      const meta = jobMeta.current.get(event.job_id);
      setJobs((prev) => applyEvent(prev, event, meta));
    }).then((stop) => {
      if (active) unlisten = stop;
      else stop();
    });

    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  const groups = useMemo(() => groupOperations(ops), [ops]);
  const selected = route.name === "tool" ? ops.find((op) => op.id === route.opId) : undefined;
  const draft = selected ? drafts[selected.id] ?? emptyDraft(selected) : null;

  const updateDraft = (op: OperationDescriptor, change: Partial<Draft>) =>
    setDrafts((prev) => ({
      ...prev,
      [op.id]: { ...(prev[op.id] ?? emptyDraft(op)), ...change },
    }));

  const choose = async (op: OperationDescriptor) => {
    try {
      const picked = await pickInputs(op);
      if (picked && picked.length > 0) updateDraft(op, { inputs: picked, error: null });
    } catch (e) {
      updateDraft(op, { error: String(e) });
    }
  };

  const chooseFolder = async (op: OperationDescriptor) => {
    try {
      const folder = await pickFolder();
      if (folder) updateDraft(op, { outputDir: folder, error: null });
    } catch (e) {
      updateDraft(op, { error: String(e) });
    }
  };

  const run = async (op: OperationDescriptor, current: Draft) => {
    try {
      const jobId = await startJob({
        operationId: op.id,
        inputs: current.inputs,
        outputDir: current.outputDir,
        params: requestParams(op, current.values),
      });
      const meta = { opId: op.id, label: op.label };
      jobMeta.current.set(jobId, meta);
      setJobs((prev) =>
        prev.some((job) => job.id === jobId)
          ? prev.map((job) => (job.id === jobId ? { ...job, ...meta } : job))
          : [newJob(jobId, meta), ...prev],
      );
      updateDraft(op, { error: null });
    } catch (e) {
      updateDraft(op, { error: String(e) });
    }
  };

  const goHome = () => setRoute({ name: "home" });

  if (route.name === "tool" && selected && draft) {
    return (
      <main className="mx-auto min-h-screen max-w-[430px] px-4 pb-12 pt-6">
        <ToolPage
          op={selected}
          inputs={draft.inputs}
          outputDir={draft.outputDir}
          values={draft.values}
          error={draft.error}
          jobs={jobs.filter((job) => job.opId === selected.id)}
          onBack={goHome}
          onChooseInputs={() => choose(selected)}
          onChooseOutput={() => chooseFolder(selected)}
          onResetOutput={() => updateDraft(selected, { outputDir: null })}
          onChange={(key, value) => updateDraft(selected, { values: { ...draft.values, [key]: value } })}
          onRun={() => run(selected, draft)}
          onCancel={(jobId) => void cancelJob(jobId)}
          onDismiss={(jobId) => setJobs((prev) => prev.filter((job) => job.id !== jobId))}
        />
      </main>
    );
  }

  return (
    <main className="mx-auto min-h-screen max-w-[430px] px-4 pb-12 pt-8">
      <header className="mb-6">
        <h1 className="text-3xl font-bold tracking-tight">ANYBENTO</h1>
      </header>

      {loadError && (
        <p role="alert" className="text-sm text-danger">
          Could not load the tools: {loadError}
        </p>
      )}

      {groups.map((group) => (
        <section key={group.name} className="mb-8" aria-label={group.name}>
          <h2 className="mb-3 text-xl font-bold">{group.name}</h2>
          <div className="grid grid-cols-2 gap-3">
            {group.operations.map((op) => (
              <OperationTile key={op.id} op={op} selected={false} onSelect={() => setRoute({ name: "tool", opId: op.id })} />
            ))}
          </div>
        </section>
      ))}

      <JobList
        jobs={jobs}
        onCancel={(jobId) => void cancelJob(jobId)}
        onDismiss={(jobId) => setJobs((prev) => prev.filter((job) => job.id !== jobId))}
      />
    </main>
  );
}
