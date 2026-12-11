import { useEffect, useMemo, useRef, useState } from "react";
import { applyEvent, newJob, type JobMeta, type JobView } from "./lib/jobs";
import { cancelJob, listOperations, onJobEvent, pickFolder, pickInputs, startJob } from "./lib/api";
import { defaultValues, groupOperations, requestParams } from "./lib/groups";
import type { OperationDescriptor, ParamValue, Range } from "./lib/types";
import { JobList } from "./components/JobList";
import { ToolList } from "./components/ToolList";
import { ToolPage } from "./components/ToolPage";

/// Which tool, if any, is open in the settings pane.
type Route = { name: "home" } | { name: "tool"; opId: string };

interface Draft {
  inputs: string[];
  /// Selected part of each input file, by path. A missing entry means the whole file.
  ranges: Record<string, Range>;
  outputDir: string | null;
  values: Record<string, ParamValue>;
  error: string | null;
}

function emptyDraft(op: OperationDescriptor): Draft {
  return { inputs: [], ranges: {}, outputDir: null, values: defaultValues(op), error: null };
}

/// Operations whose files each have their own selection (Merge).
const SELECTS_PER_FILE = "audio.concat";

/// Wide windows show settings on the left and the tool list on the right.
/// Narrow windows show one of them at a time; the Back button returns to the list.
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

  /// Sets several option values at once, based on the latest draft.
  const updateValues = (op: OperationDescriptor, changes: Record<string, ParamValue>) =>
    setDrafts((prev) => {
      const current = prev[op.id] ?? emptyDraft(op);
      return { ...prev, [op.id]: { ...current, values: { ...current.values, ...changes } } };
    });

  /// Adds picked files to a multi-file tool, or replaces the file of a single-file tool.
  const choose = async (op: OperationDescriptor) => {
    try {
      const picked = await pickInputs(op);
      if (!picked || picked.length === 0) return;
      if (op.input.multiple) {
        setDrafts((prev) => {
          const current = prev[op.id] ?? emptyDraft(op);
          const added = picked.filter((path) => !current.inputs.includes(path));
          return { ...prev, [op.id]: { ...current, inputs: [...current.inputs, ...added], error: null } };
        });
      } else {
        updateDraft(op, { inputs: picked, error: null });
      }
    } catch (e) {
      updateDraft(op, { error: String(e) });
    }
  };

  const removeInput = (op: OperationDescriptor, path: string) =>
    setDrafts((prev) => {
      const current = prev[op.id] ?? emptyDraft(op);
      const { [path]: _removed, ...ranges } = current.ranges;
      return { ...prev, [op.id]: { ...current, inputs: current.inputs.filter((p) => p !== path), ranges } };
    });

  const setRange = (op: OperationDescriptor, path: string, start: number, end: number) =>
    setDrafts((prev) => {
      const current = prev[op.id] ?? emptyDraft(op);
      return { ...prev, [op.id]: { ...current, ranges: { ...current.ranges, [path]: { start, end } } } };
    });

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
        params:
          op.id === SELECTS_PER_FILE
            ? {
                ...requestParams(op, current.values),
                // One entry per file, in order: null keeps the whole file.
                ranges: JSON.stringify(current.inputs.map((path) => current.ranges[path] ?? null)),
              }
            : requestParams(op, current.values),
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

  const cancel = (jobId: number) => void cancelJob(jobId);
  const dismiss = (jobId: number) => setJobs((prev) => prev.filter((job) => job.id !== jobId));
  const goHome = () => setRoute({ name: "home" });
  const open = (opId: string) => setRoute({ name: "tool", opId });

  const settingsOpen = route.name === "tool" && selected && draft;

  return (
    <div className="min-h-screen bg-page lg:grid lg:h-screen lg:grid-cols-[minmax(0,3fr)_minmax(0,2fr)] lg:overflow-hidden">
      <section
        className={`px-4 pb-10 pt-6 lg:h-screen lg:overflow-y-auto lg:px-8 ${route.name === "home" ? "" : "hidden lg:block"}`}
      >
        <p className="text-xs font-semibold tracking-[0.2em] text-muted">ANYBENTO</p>
        <h1 className="mb-6 text-3xl font-bold tracking-tight">Tools</h1>

        {loadError && (
          <p role="alert" className="mb-4 text-sm text-danger">
            Could not load the tools: {loadError}
          </p>
        )}

        <ToolList groups={groups} onOpen={open} />

        <JobList jobs={jobs} onCancel={cancel} onDismiss={dismiss} />
      </section>

      <section
        aria-label="Tool settings"
        className={`bg-panel px-4 pb-10 pt-6 lg:h-screen lg:overflow-y-auto lg:border-l lg:border-line ${
          settingsOpen ? "" : "hidden lg:block"
        }`}
      >
        {settingsOpen ? (
          <ToolPage
            op={selected}
            inputs={draft.inputs}
            ranges={draft.ranges}
            onRemoveInput={(path) => removeInput(selected, path)}
            onSetRange={(path, start, end) => setRange(selected, path, start, end)}
            outputDir={draft.outputDir}
            values={draft.values}
            error={draft.error}
            jobs={jobs.filter((job) => job.opId === selected.id)}
            onBack={goHome}
            onReset={() => updateDraft(selected, emptyDraft(selected))}
            onChooseInputs={() => choose(selected)}
            onChooseOutput={() => chooseFolder(selected)}
            onResetOutput={() => updateDraft(selected, { outputDir: null })}
            onChange={(key, value) =>
              // A codec belongs to one format, so changing format resets it to Auto.
              updateValues(
                selected,
                key === "format" && selected.params.some((p) => p.key === "codec")
                  ? { format: value, codec: "auto" }
                  : { [key]: value },
              )
            }
            onChangeMany={(changes) => updateValues(selected, changes)}
            onRun={() => run(selected, draft)}
            onCancel={cancel}
            onDismiss={dismiss}
          />
        ) : (
          <p className="pt-24 text-center text-sm text-muted">Choose a tool to see its settings.</p>
        )}
      </section>
    </div>
  );
}
