// Mirrors the serde output of crates/core and crates/job-manager.

export type Tone = "primary" | "accent" | "neutral";

export interface SelectOption {
  value: string;
  label: string;
}

export type ParamKind =
  | { type: "number"; default: number; min: number; max: number; step: number }
  | { type: "text"; default: string; placeholder: string }
  | { type: "select"; default: string; options: SelectOption[] }
  | { type: "slider"; default: number; min: number; max: number; step: number; help: string }
  | { type: "toggle"; default: boolean; help: string }
  | { type: "heading" }
  | { type: "file"; default: string; extensions: string[] };

/// Shows a parameter only when another parameter has this value.
export interface Condition {
  key: string;
  value: string;
}

export interface ParamSpec {
  key: string;
  label: string;
  kind: ParamKind;
  visible_when: Condition[];
  help: string | null;
}

export interface InputSpec {
  label: string;
  extensions: string[];
  multiple: boolean;
}

export interface OperationDescriptor {
  id: string;
  label: string;
  group: string;
  icon: string;
  tone: Tone;
  input: InputSpec;
  params: ParamSpec[];
}

/// A part of an audio file to keep, in seconds.
export interface Range {
  start: number;
  end: number;
}

/// Peak levels and length of an audio file, from the backend.
export interface Waveform {
  duration: number;
  peaks: number[];
  /// Average bitrate in kb/s (0 when unknown).
  bitrate_kbps: number;
}

export type ParamValue = string | number | boolean;

export type JobEvent =
  | { event: "started"; job_id: number; operation: string }
  | { event: "progress"; job_id: number; percent: number; stage: string; message: string }
  | { event: "finished"; job_id: number; outputs: string[] }
  | { event: "failed"; job_id: number; error: string }
  | { event: "cancelled"; job_id: number };
