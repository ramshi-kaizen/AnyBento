import { useEffect, useState } from "react";
import { ArrowLeft } from "lucide-react";
import { audioWaveform } from "../lib/api";
import type { JobView } from "../lib/jobs";
import type { OperationDescriptor, ParamSpec, ParamValue, Range, Waveform } from "../lib/types";
import { fileName, visibleParams } from "../lib/groups";
import { convertFileSrc } from "@tauri-apps/api/core";
import { JobList } from "./JobList";
import { MergeFiles } from "./MergeFiles";
import { TrimSelector } from "./TrimSelector";
import { VideoFramePicker } from "./VideoFramePicker";
import { WatermarkPreview } from "./WatermarkPreview";
import { VideoStage } from "./VideoStage";
import { AreaSelect } from "./AreaSelect";
import { Dropdown } from "./Dropdown";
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
  /// Opens the file dialog for a file-type option, identified by its key.
  onChooseFile: (key: string) => void;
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

/// Number of bars drawn in the trim waveform.
const WAVEFORM_BARS = 240;

/// The help text under a control: its own help, or a toggle's or slider's help.
function helpOf(param: ParamSpec): string | null {
  if (param.kind.type === "toggle" || param.kind.type === "slider") {
    return param.kind.help || param.help;
  }
  return param.help;
}

/// Bitrate slider limits and the MP3 rates LAME produces, in kb/s (matches the engine).
const BITRATE_MIN = 8;
const BITRATE_MAX = 320;
const MP3_BITRATES = [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];

/// The largest MP3 rate that does not exceed `kbps`, as the encoder will use it.
function mp3RateAtMost(kbps: number): number {
  return MP3_BITRATES.filter((rate) => rate <= kbps).pop() ?? BITRATE_MIN;
}

/// Full settings page for one tool. The back button returns to the tool list.
export function ToolPage(props: Props) {
  const { op, inputs, outputDir, values, error, jobs, onChangeMany } = props;
  const ready = inputs.length > 0;
  // Trim and Omit pick a range on the waveform; Split picks one point; Bitrate reads the file's rate.
  const isTrim = op.id === "audio.trim" || op.id === "audio.omit";
  const isSplit = op.id === "audio.split";
  const isBitrate = op.id === "audio.bitrate";
  const hasWave = isTrim || isSplit || isBitrate;
  // Extract Photo picks one frame in a video player; the time is written to "time".
  const isFrame = op.id === "video.extract_photo";
  // Video Split picks its point on the video's own timeline, with no waveform.
  const isVideoSplit = op.id === "video.split";
  // Video Omit picks the part to remove as a range on the video's own timeline.
  const isVideoOmit = op.id === "video.omit";
  // Add watermark previews the video with the image over it; its file and sliders sit in the form below.
  const isWatermark = op.id === "video.watermark";
  const isMirror = op.id === "video.mirror";
  const isRemoveWatermark = op.id === "video.remove_watermark";
  const isMerge = op.id === "audio.concat" || op.id === "video.join";
  const firstInput = inputs[0];

  const [wave, setWave] = useState<Waveform | null>(null);
  const [waveError, setWaveError] = useState<string | null>(null);
  const [loadingWave, setLoadingWave] = useState(false);
  // Length of the chosen video, read from the player when it loads (Video Split only).
  const [videoLength, setVideoLength] = useState<number | null>(null);
  const videoWave: Waveform | null = videoLength ? { duration: videoLength, peaks: [], bitrate_kbps: 0 } : null;

  // A newly chosen video has not loaded yet, so forget the old length.
  useEffect(() => {
    if (isVideoSplit || isVideoOmit) setVideoLength(null);
  }, [isVideoSplit, isVideoOmit, firstInput]);

  // Reads the waveform of the chosen file and sets the defaults for its tool.
  useEffect(() => {
    if (!hasWave) return;
    setWave(null);
    setWaveError(null);
    if (!firstInput) return;
    let active = true;
    setLoadingWave(true);
    audioWaveform(firstInput, WAVEFORM_BARS)
      .then((result) => {
        if (!active) return;
        setWave(result);
        if (result.duration > 0 && isTrim) {
          onChangeMany({ start: "0", end: result.duration.toFixed(3) });
        }
        if (result.duration > 0 && isSplit) {
          onChangeMany({ point: (result.duration / 2).toFixed(3) });
        }
        if (isBitrate && result.bitrate_kbps > 0) {
          // Start at the file's own bitrate, so nothing changes until the user moves the slider.
          const original = Math.min(BITRATE_MAX, Math.max(BITRATE_MIN, Math.round(result.bitrate_kbps)));
          onChangeMany({ bitrate: String(original) });
        }
      })
      .catch((e) => active && setWaveError(String(e)))
      .finally(() => active && setLoadingWave(false));
    return () => {
      active = false;
    };
    // The defaults are set once per file; onChangeMany is stable enough for that.
  }, [hasWave, firstInput]);

  // A newly chosen video starts at its first frame.
  useEffect(() => {
    if (isFrame && firstInput) onChangeMany({ time: "0" });
  }, [isFrame, firstInput]);

  const formParams = visibleParams(op, values).filter((param) => {
    if (isTrim) return param.key !== "start" && param.key !== "end";
    if (isSplit || isVideoSplit) return param.key !== "point";
    if (isVideoOmit) return param.key !== "start" && param.key !== "end";
    if (isRemoveWatermark) return !param.key.startsWith("rect_");
    if (isBitrate) return param.key !== "bitrate";
    if (isFrame) return param.key !== "time";
    return true;
  });
  const trimStart = Number.parseFloat(String(values.start ?? "0")) || 0;
  const trimEndValue = String(values.end ?? "");
  const trimEnd = trimEndValue === "" ? (wave?.duration ?? 0) : Number.parseFloat(trimEndValue) || 0;
  const splitPoint = Number.parseFloat(String(values.point ?? "0")) || 0;
  const area = {
    x: Number.parseFloat(String(values.rect_x ?? 0)) || 0,
    y: Number.parseFloat(String(values.rect_y ?? 0)) || 0,
    w: Number.parseFloat(String(values.rect_w ?? 0)) || 0,
    h: Number.parseFloat(String(values.rect_h ?? 0)) || 0,
  };

  // Bitrate: the slider runs from the minimum up to the file's own rate.
  const originalKbps = wave && wave.bitrate_kbps > 0 ? Math.round(wave.bitrate_kbps) : null;
  const bitrateMax = originalKbps === null ? BITRATE_MAX : Math.min(BITRATE_MAX, Math.max(BITRATE_MIN, originalKbps));
  const bitrateValue = Number.parseFloat(String(values.bitrate ?? 128)) || 128;
  const newKbps = mp3RateAtMost(Math.min(bitrateValue, bitrateMax));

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
          media={op.id === "video.join" ? "Video" : "Audio"}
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

      {isFrame && (
        <div className={CARD}>
          <VideoFramePicker
            src={firstInput ? convertFileSrc(firstInput) : null}
            onChange={(seconds) => onChangeMany({ time: seconds.toFixed(3) })}
          />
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

      {isSplit && (
        <div className={`${CARD} space-y-3`}>
          <p className="text-sm font-medium text-fg">Select a point</p>
          <TrimSelector
            point
            src={firstInput ? convertFileSrc(firstInput) : null}
            wave={wave}
            loading={loadingWave}
            error={waveError}
            start={splitPoint}
            end={wave?.duration ?? 0}
            onChange={(point) => onChangeMany({ point: point.toFixed(3) })}
          />
        </div>
      )}

      {isVideoSplit && (
        <div className={`${CARD} space-y-3`}>
          <p className="text-sm font-medium text-fg">Select a point</p>
          <TrimSelector
            point
            video
            src={firstInput ? convertFileSrc(firstInput) : null}
            wave={videoWave}
            loading={Boolean(firstInput)}
            error={null}
            start={splitPoint}
            end={videoLength ?? 0}
            onLoaded={(seconds) => {
              if (!(seconds > 0)) return;
              setVideoLength(seconds);
              onChangeMany({ point: (seconds / 2).toFixed(3) });
            }}
            onChange={(point) => onChangeMany({ point: point.toFixed(3) })}
          />
        </div>
      )}

      {isWatermark && (
        <div className={CARD}>
          <WatermarkPreview
            video={firstInput ? convertFileSrc(firstInput) : null}
            image={values.watermark ? convertFileSrc(String(values.watermark)) : null}
            size={Number.parseFloat(String(values.size ?? 20)) || 20}
            x={Number.parseFloat(String(values.position_x ?? 50)) || 0}
            y={Number.parseFloat(String(values.position_y ?? 90)) || 0}
          />
        </div>
      )}

      {isMirror && (
        <div className={CARD}>
          <VideoStage
            src={firstInput ? convertFileSrc(firstInput) : null}
            flip={values.direction === "vertical" ? "vertical" : "horizontal"}
          />
        </div>
      )}

      {isRemoveWatermark && (
        <div className={`${CARD} space-y-3`}>
          <p className="text-sm font-medium text-fg">Select the watermark area</p>
          <VideoStage src={firstInput ? convertFileSrc(firstInput) : null}>
            {firstInput && (
              <AreaSelect
                area={area}
                onChange={(next) =>
                  onChangeMany({
                    rect_x: next.x.toFixed(2),
                    rect_y: next.y.toFixed(2),
                    rect_w: next.w.toFixed(2),
                    rect_h: next.h.toFixed(2),
                  })
                }
              />
            )}
          </VideoStage>
        </div>
      )}

      {isVideoOmit && (
        <div className={`${CARD} space-y-3`}>
          <p className="text-sm font-medium text-fg">Select the part to remove</p>
          <TrimSelector
            video
            src={firstInput ? convertFileSrc(firstInput) : null}
            wave={videoWave}
            loading={Boolean(firstInput)}
            error={null}
            start={trimStart}
            end={Number.parseFloat(String(values.end ?? "")) || 0}
            onLoaded={(seconds) => {
              if (!(seconds > 0)) return;
              setVideoLength(seconds);
              // Start with the middle half selected, so the default already removes something.
              onChangeMany({ start: (seconds / 4).toFixed(3), end: ((seconds * 3) / 4).toFixed(3) });
            }}
            onChange={(start, end) => onChangeMany({ start: start.toFixed(3), end: end.toFixed(3) })}
          />
        </div>
      )}

      {isBitrate && (
        <div className={`${CARD} space-y-5`}>
          <div className="space-y-2 text-fg">
            <p className="text-lg">
              Original Bitrate{" "}
              <span className="font-bold">{originalKbps === null ? "—" : `${originalKbps} kb/s`}</span>
            </p>
            <p className="text-lg">
              New bitrate{" "}
              <span className="font-bold underline underline-offset-4">{`${newKbps} kb/s`}</span>
            </p>
            {newKbps !== bitrateValue && (
              <p className="text-xs text-muted">MP3 uses standard rates, so the slider value is rounded down.</p>
            )}
          </div>
          <div className="flex items-center gap-4">
            <input
              id={`param-${op.id}-bitrate`}
              type="range"
              aria-label="New bitrate"
              min={BITRATE_MIN}
              max={bitrateMax}
              step={1}
              value={bitrateValue}
              disabled={!firstInput}
              onChange={(e) => props.onChange("bitrate", e.target.value)}
              className="h-2 flex-1 accent-light"
            />
          </div>
        </div>
      )}

      {formParams.length > 0 && (
        <div className={`${CARD} grid grid-cols-2 gap-x-3 gap-y-5`}>
          {formParams.map((param) => {
            const id = `param-${op.id}-${param.key}`;
            if (param.kind.type === "heading") {
              return (
                <h2 key={param.key} className="col-span-2 border-b border-line pb-2 text-sm font-semibold text-fg">
                  {param.label}
                </h2>
              );
            }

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
                  <span className="min-w-0">
                    <span className="block text-sm font-medium text-fg">{param.label}</span>
                    {helpOf(param) && <span className="block text-xs text-muted">{helpOf(param)}</span>}
                  </span>
                </label>
              );
            }

            if (param.kind.type === "select") {
              return (
                <div key={param.key} className="min-w-0 space-y-2">
                  <label htmlFor={id} className="block text-sm font-medium text-fg">
                    {param.label}
                  </label>
                  <Dropdown
                    id={id}
                    value={value as string}
                    options={param.kind.options}
                    onChange={(next) => props.onChange(param.key, next)}
                  />
                  {helpOf(param) && <p className="text-xs text-muted">{helpOf(param)}</p>}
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

                {param.kind.type === "file" && (
                  <div className="flex items-center justify-between gap-3">
                    <span className="min-w-0 truncate text-sm text-fg" title={String(value)}>
                      {value ? fileName(String(value)) : "No file chosen"}
                    </span>
                    <Button variant="light" onClick={() => props.onChooseFile(param.key)}>
                      Browse
                    </Button>
                  </div>
                )}

                {helpOf(param) && <p className="text-xs text-muted">{helpOf(param)}</p>}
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
        {isTrim ? "Start" : isFrame ? "Export Frame" : `Run ${op.label}`}
      </Button>

      <JobList jobs={jobs} onCancel={props.onCancel} onDismiss={props.onDismiss} />
    </section>
  );
}
