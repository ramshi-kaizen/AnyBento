import { useEffect, useState } from "react";
import { ArrowLeft, ChevronDown } from "lucide-react";
import { audioWaveform } from "../lib/api";
import type { JobView } from "../lib/jobs";
import type { OperationDescriptor, ParamValue, Range, Waveform } from "../lib/types";
import { fileName, visibleParams } from "../lib/groups";
import { convertFileSrc } from "@tauri-apps/api/core";
import { JobList } from "./JobList";
import { MergeFiles } from "./MergeFiles";
import { TrimSelector } from "./TrimSelector";
import { Button } from "./ui/button";
import { Input } from "./ui/input";

interface Props {
  op: OperationDescriptor;
  inputs: string[];
  ranges: Record<string, Range>;
  outputDir: string | null;
  values: Record<string, ParamValue>;
  error: string | null;
  jobs: JobView[];
  onBack: () => void;
  onReset: () => void;
  onChooseInputs: () => void;
  onChooseOutput: () => void;
  onResetOutput: () => void;
  onChange: (key: string, value: ParamValue) => void;
  onChangeMany: (changes: Record<string, ParamValue>) => void;
  onRemoveInput: (path: string) => void;
  onSetRange: (path: string, start: number, end: number) => void;
  onRun: () => void;
  onCancel: (jobId: number) => void;
  onDismiss: (jobId: number) => void;
}

const CARD = "rounded-2xl bg-tile p-4";
const CAPTION = "text-xs font-medium uppercase tracking-[0.15em] text-muted";
const CONTROL = "h-11 rounded-xl bg-page px-4 text-sm text-fg ring-1 ring-line focus:outline-none focus:ring-2 focus:ring-blue";

/// Number of bars drawn in the trim waveform.
const WAVEFORM_BARS = 240;

/// Full settings page for one tool. The back button returns to the tool list.
export function ToolPage(props: Props) {
  const { op, inputs, outputDir, values, error, jobs, onChangeMany } = props;
  const ready = inputs.length > 0;
  const isTrim = op.id === "audio.trim";
  const isMerge = op.id === "audio.concat";
  const firstInput = inputs[0];

  const [wave, setWave] = useState<Waveform | null>(null);
  const [waveError, setWaveError] = useState<string | null>(null);
  const [loadingWave, setLoadingWave] = useState(false);

  // Reads the waveform of the chosen file and selects the whole file.
  useEffect(() => {
    if (!isTrim) return;
    setWave(null);
    setWaveError(null);
    if (!firstInput) return;
    let active = true;
    setLoadingWave(true);
    audioWaveform(firstInput, WAVEFORM_BARS)
      .then((result) => {
        if (!active) return;
        setWave(result);
        if (result.duration > 0) {
          onChangeMany({ start: "0", end: result.duration.toFixed(3) });
        }
      })
      .catch((e) => active && setWaveError(String(e)))
      .finally(() => active && setLoadingWave(false));
    return () => {
      active = false;
    };
    // The selection is set once per file; onChangeMany is stable enough for that.
  }, [isTrim, firstInput]);

  const formParams = visibleParams(op, values).filter(
    (param) => !isTrim || (param.key !== "start" && param.key !== "end"),
  );
  const trimStart = Number.parseFloat(String(values.start ?? "0")) || 0;
  const trimEndValue = String(values.end ?? "");
  const trimEnd = trimEndValue === "" ? (wave?.duration ?? 0) : Number.parseFloat(trimEndValue) || 0;

  return (
    <section aria-label={`${op.label} settings`} className="space-y-4">
      <header className="flex items-center gap-4">
        <button
          type="button"
          onClick={props.onBack}
          aria-label="Back to all tools"
          className="flex h-10 w-10 shrink-0 items-center justify-center rounded-full bg-tile text-fg ring-1 ring-line transition hover:bg-line focus-visible:outline-2 focus-visible:outline-blue"
        >
          <ArrowLeft size={18} aria-hidden="true" />
        </button>
        <div className="min-w-0">
          <p className={CAPTION}>{op.group}</p>
          <h1 className="truncate text-3xl font-bold tracking-tight">{op.label}</h1>
        </div>
        <Button variant="light" className="ml-auto shrink-0" onClick={props.onReset}>
          Reset
        </Button>
      </header>

      {isMerge ? (
        <MergeFiles
          inputs={inputs}
          ranges={props.ranges}
          onAdd={props.onChooseInputs}
          onRemove={props.onRemoveInput}
          onSetRange={props.onSetRange}
        />
      ) : (
      <div className={`${CARD} flex items-center justify-between gap-3`}>
        <div className="min-w-0">
          <p className={CAPTION}>{op.input.label}</p>
          {inputs.length > 0 ? (
            <ul className="mt-2 max-h-40 space-y-1 overflow-auto text-sm text-fg">
              {inputs.map((path) => (
                <li key={path} className="truncate" title={path}>
                  {fileName(path)}
                </li>
              ))}
            </ul>
          ) : (
            <p className="mt-2 text-sm text-muted">No file chosen yet.</p>
          )}
        </div>
        <Button variant="dark" onClick={props.onChooseInputs}>
          {ready ? "Change" : "Choose"}
        </Button>
      </div>
      )}

      {isTrim && (
        <div className={CARD}>
          <TrimSelector
            src={firstInput ? convertFileSrc(firstInput) : null}
            wave={wave}
            loading={loadingWave}
            error={waveError}
            start={trimStart}
            end={trimEnd}
            onChange={(start, end) =>
              onChangeMany({ start: start.toFixed(3), end: end.toFixed(3) })
            }
          />
        </div>
      )}

      {formParams.length > 0 && (
        <div className={`${CARD} grid grid-cols-2 gap-x-3 gap-y-5`}>
          {formParams.map((param) => {
            const id = `param-${op.id}-${param.key}`;
            const value = values[param.key] ?? param.kind.default;

            if (param.kind.type === "toggle") {
              return (
                <label key={param.key} htmlFor={id} className="col-span-2 flex items-start gap-3">
                  <input
                    id={id}
                    type="checkbox"
                    checked={value === true}
                    onChange={(e) => props.onChange(param.key, e.target.checked)}
                    className="mt-0.5 h-5 w-5 shrink-0 accent-blue"
                  />
                  <span className="text-sm font-medium text-fg">{param.label}</span>
                </label>
              );
            }

            if (param.kind.type === "select") {
              return (
                <div key={param.key} className="min-w-0 space-y-2">
                  <label htmlFor={id} className="block text-sm font-medium text-fg">
                    {param.label}
                  </label>
                  <div className="relative">
                    <select
                      id={id}
                      value={value as string}
                      onChange={(e) => props.onChange(param.key, e.target.value)}
                      style={{ colorScheme: "dark" }}
                      className={`${CONTROL} w-full appearance-none pr-10`}
                    >
                      {param.kind.options.map((option) => (
                        <option key={option.value} value={option.value} className="bg-page text-fg">
                          {option.label}
                        </option>
                      ))}
                    </select>
                    <ChevronDown
                      size={16}
                      aria-hidden="true"
                      className="pointer-events-none absolute right-4 top-1/2 -translate-y-1/2 text-muted"
                    />
                  </div>
                </div>
              );
            }

            return (
              <div key={param.key} className="col-span-2 space-y-2">
                <label htmlFor={id} className="block text-sm font-medium text-fg">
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
                  <div className="flex items-center gap-4">
                    <input
                      id={id}
                      type="range"
                      min={param.kind.min}
                      max={param.kind.max}
                      step={param.kind.step}
                      value={value as number}
                      onChange={(e) => props.onChange(param.key, e.target.value)}
                      className="h-2 flex-1 accent-light"
                    />
                    <Input
                      type="number"
                      aria-label={`${param.label} value`}
                      min={param.kind.min}
                      max={param.kind.max}
                      step={param.kind.step}
                      value={value as number}
                      onChange={(e) => props.onChange(param.key, e.target.value)}
                      className="w-24 bg-light text-center font-semibold text-dark ring-0"
                    />
                  </div>
                )}

                {param.kind.type === "text" && (
                  <Input
                    id={id}
                    type="text"
                    placeholder={param.kind.placeholder}
                    value={value as string}
                    onChange={(e) => props.onChange(param.key, e.target.value)}
                    className="h-11 rounded-xl"
                  />
                )}
              </div>
            );
          })}
        </div>
      )}

      <div className={`${CARD} flex items-center justify-between gap-3`}>
        <div className="min-w-0">
          <p className={CAPTION}>Save to</p>
          <p className="mt-2 truncate text-sm text-fg" title={outputDir ?? undefined}>
            {outputDir ? fileName(outputDir) : "Same folder as the input"}
          </p>
        </div>
        <div className="flex shrink-0 gap-2">
          {outputDir && (
            <Button variant="ghost" onClick={props.onResetOutput}>
              Default
            </Button>
          )}
          <Button variant="light" onClick={props.onChooseOutput}>
            Folder
          </Button>
        </div>
      </div>

      {error && (
        <p role="alert" className="text-sm text-danger">
          {error}
        </p>
      )}

      <Button
        variant="primary"
        className="h-12 w-full rounded-2xl text-base font-semibold"
        disabled={!ready}
        onClick={props.onRun}
      >
        {isTrim ? "Start" : `Run ${op.label}`}
      </Button>

      <JobList jobs={jobs} onCancel={props.onCancel} onDismiss={props.onDismiss} />
    </section>
  );
}
