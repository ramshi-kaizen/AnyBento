import { ArrowLeft, ChevronDown } from "lucide-react";
import type { JobView } from "../lib/jobs";
import type { OperationDescriptor, ParamValue } from "../lib/types";
import { fileName } from "../lib/groups";
import { JobList } from "./JobList";
import { Button } from "./ui/button";
import { Input } from "./ui/input";

interface Props {
  op: OperationDescriptor;
  inputs: string[];
  outputDir: string | null;
  values: Record<string, ParamValue>;
  error: string | null;
  jobs: JobView[];
  onBack: () => void;
  onChooseInputs: () => void;
  onChooseOutput: () => void;
  onResetOutput: () => void;
  onChange: (key: string, value: ParamValue) => void;
  onRun: () => void;
  onCancel: (jobId: number) => void;
  onDismiss: (jobId: number) => void;
}

const SECTION = "rounded-xl bg-tile p-4 ring-1 ring-cream/15";

/// Full-screen settings for one tool, opened from its tile. Back returns to the tool list.
export function ToolPage(props: Props) {
  const { op, inputs, outputDir, values, error, jobs } = props;
  const ready = inputs.length > 0;

  return (
    <section aria-label={`${op.label} settings`} className="space-y-4">
      <header className="flex items-center gap-3">
        <Button variant="ghost" onClick={props.onBack} aria-label="Back to all tools">
          <ArrowLeft size={18} aria-hidden="true" />
          Back
        </Button>
        <div className="min-w-0">
          <p className="text-xs uppercase tracking-wide text-cream/60">{op.group}</p>
          <h1 className="truncate text-2xl font-bold">{op.label}</h1>
        </div>
      </header>

      <div className={SECTION}>
        <div className="flex items-center justify-between gap-2">
          <span className="text-xs uppercase tracking-wide text-cream/60">{op.input.label}</span>
          <Button onClick={props.onChooseInputs}>{ready ? "Change" : "Choose"}</Button>
        </div>
        {ready ? (
          <ul className="mt-2 max-h-40 space-y-1 overflow-auto text-sm text-cream/90">
            {inputs.map((path) => (
              <li key={path} className="truncate" title={path}>
                {fileName(path)}
              </li>
            ))}
          </ul>
        ) : (
          <p className="mt-2 text-sm text-cream/60">No file chosen yet.</p>
        )}
      </div>

      {op.params.length > 0 && (
        <div className={`${SECTION} space-y-5`}>
          {op.params.map((param) => {
            const id = `param-${op.id}-${param.key}`;
            const value = values[param.key] ?? param.kind.default;

            if (param.kind.type === "toggle") {
              return (
                <label key={param.key} htmlFor={id} className="flex items-start gap-3">
                  <input
                    id={id}
                    type="checkbox"
                    checked={value === true}
                    onChange={(e) => props.onChange(param.key, e.target.checked)}
                    className="mt-0.5 h-4 w-4 shrink-0 accent-lime"
                  />
                  <span className="space-y-0.5">
                    <span className="block text-sm text-cream/90">{param.label}</span>
                    <span className="block text-xs text-cream/60">{param.kind.help}</span>
                  </span>
                </label>
              );
            }

            return (
              <div key={param.key} className="space-y-1">
                <label htmlFor={id} className="block text-sm text-cream/80">
                  {param.label}
                </label>

                {param.kind.type === "number" && (
                  <Input
                    id={id}
                    type="number"
                    min={param.kind.min}
                    max={param.kind.max}
                    step={param.kind.step}
                    value={value as number}
                    onChange={(e) => props.onChange(param.key, e.target.value)}
                  />
                )}

                {param.kind.type === "slider" && (
                  <div className="space-y-2">
                    <div className="flex items-center gap-3">
                      <input
                        id={id}
                        type="range"
                        min={param.kind.min}
                        max={param.kind.max}
                        step={param.kind.step}
                        value={value as number}
                        onChange={(e) => props.onChange(param.key, e.target.value)}
                        className="h-2 flex-1 accent-lime"
                      />
                      <Input
                        type="number"
                        aria-label={`${param.label} value`}
                        min={param.kind.min}
                        max={param.kind.max}
                        step={param.kind.step}
                        value={value as number}
                        onChange={(e) => props.onChange(param.key, e.target.value)}
                        className="w-20"
                      />
                    </div>
                    <p className="text-xs text-cream/60">{param.kind.help}</p>
                  </div>
                )}

                {param.kind.type === "text" && (
                  <Input
                    id={id}
                    type="text"
                    placeholder={param.kind.placeholder}
                    value={value as string}
                    onChange={(e) => props.onChange(param.key, e.target.value)}
                  />
                )}

                {param.kind.type === "select" && (
                  <div className="relative">
                    <select
                      id={id}
                      value={value as string}
                      onChange={(e) => props.onChange(param.key, e.target.value)}
                      style={{ colorScheme: "dark" }}
                      className="h-9 w-full appearance-none rounded-lg bg-ink pl-3 pr-9 text-sm text-cream ring-1 ring-cream/15 focus:outline-none focus:ring-2 focus:ring-lime"
                    >
                      {param.kind.options.map((option) => (
                        <option key={option.value} value={option.value} className="bg-ink text-cream">
                          {option.label}
                        </option>
                      ))}
                    </select>
                    <ChevronDown
                      size={16}
                      aria-hidden="true"
                      className="pointer-events-none absolute right-3 top-1/2 -translate-y-1/2 text-cream/70"
                    />
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}

      <div className={`${SECTION} flex items-center justify-between gap-2 text-sm`}>
        <div className="min-w-0">
          <div className="text-cream/60">Save to</div>
          <div className="truncate" title={outputDir ?? undefined}>
            {outputDir ? fileName(outputDir) : "Same folder as the input"}
          </div>
        </div>
        <div className="flex shrink-0 gap-1">
          {outputDir && (
            <Button variant="ghost" onClick={props.onResetOutput}>
              Reset
            </Button>
          )}
          <Button onClick={props.onChooseOutput}>Folder</Button>
        </div>
      </div>

      {error && (
        <p role="alert" className="text-sm text-danger">
          {error}
        </p>
      )}

      <Button variant="primary" className="h-11 w-full" disabled={!ready} onClick={props.onRun}>
        Run {op.label}
      </Button>

      <JobList jobs={jobs} onCancel={props.onCancel} onDismiss={props.onDismiss} />
    </section>
  );
}
