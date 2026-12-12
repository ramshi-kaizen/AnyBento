import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { JobEvent, OperationDescriptor, ParamValue, Waveform } from "./types";

export interface StartJobRequest {
  operationId: string;
  inputs: string[];
  outputDir: string | null;
  params: Record<string, ParamValue>;
}

export const listOperations = () => invoke<OperationDescriptor[]>("list_operations");

export const pickInputs = (op: OperationDescriptor) =>
  invoke<string[] | null>("pick_inputs", {
    label: op.input.label,
    extensions: op.input.extensions,
    multiple: op.input.multiple,
  });

/// Opens a dialog for one file. Returns its path, or null when the user cancels.
export const pickFile = (label: string, extensions: string[]) =>
  invoke<string[] | null>("pick_inputs", { label, extensions, multiple: false }).then(
    (paths) => paths?.[0] ?? null,
  );

export const audioWaveform =(path: string, bins: number) =>
  invoke<Waveform>("audio_waveform", { path, bins });

export const pickFolder = () => invoke<string | null>("pick_folder");

export const startJob = (request: StartJobRequest) => invoke<number>("start_job", { request });

export const cancelJob = (jobId: number) => invoke<boolean>("cancel_job", { jobId });

export const onJobEvent = (handler: (event: JobEvent) => void): Promise<UnlistenFn> =>
  listen<JobEvent>("job-event", (message) => handler(message.payload));
