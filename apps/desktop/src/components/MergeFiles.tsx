import { useEffect, useRef, useState } from "react";
import { Minus, Plus } from "lucide-react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { audioWaveform } from "../lib/api";
import { fileName } from "../lib/groups";
import type { Range, Waveform } from "../lib/types";
import { TrimSelector } from "./TrimSelector";
import { Button } from "./ui/button";

/// Number of bars drawn in each file's waveform.
const WAVEFORM_BARS = 240;

interface Props {
  /// Which kind of file is listed, for the labels.
  media: "Audio" | "Video";
  inputs: string[];
  ranges: Record<string, Range>;
  onAdd: () => void;
  onRemove: (path: string) => void;
  onSetRange: (path: string, start: number, end: number) => void;
}

/// The files to merge: one waveform and selection per file, a plus button to add
/// files, and a minus button on each file to remove it.
export function MergeFiles({ media, inputs, ranges, onAdd, onRemove, onSetRange }: Props) {
  const [waves, setWaves] = useState<Record<string, Waveform>>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const requested = useRef(new Set<string>());

  // Reads the waveform of every audio file once. Video files have no waveform to read.
  useEffect(() => {
    if (media === "Video") return;
    for (const path of inputs) {
      if (requested.current.has(path)) continue;
      requested.current.add(path);
      audioWaveform(path, WAVEFORM_BARS)
        .then((wave) => setWaves((prev) => ({ ...prev, [path]: wave })))
        .catch((e) => setErrors((prev) => ({ ...prev, [path]: String(e) })));
    }
  }, [inputs, media]);

  // A video reports its length when its preview loads; that is the only timing it needs.
  const onVideoLoaded = (path: string, seconds: number) => {
    setWaves((prev) =>
      prev[path] ? prev : { ...prev, [path]: { duration: seconds, peaks: [], bitrate_kbps: 0 } },
    );
  };

  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between">
        <p className="text-xs font-medium uppercase tracking-[0.15em] text-muted">
          {media} files ({inputs.length})
        </p>
        <Button variant="light" className="h-9 w-9 rounded-full p-0" onClick={onAdd} aria-label={`Add ${media.toLowerCase()}`}>
          <Plus size={18} aria-hidden="true" />
        </Button>
      </div>

      {inputs.length === 0 && (
        <p className="rounded-2xl bg-tile p-4 text-sm text-muted">No files yet. Press + to add {media.toLowerCase()}.</p>
      )}

      {inputs.map((path) => {
        const wave = waves[path] ?? null;
        // A file with no saved selection plays whole.
        const range = ranges[path] ?? { start: 0, end: wave?.duration ?? 0 };
        return (
          <div key={path} className="space-y-3 rounded-2xl bg-tile p-4">
            <div className="flex items-center justify-between gap-2">
              <span className="min-w-0 truncate text-sm font-medium text-fg" title={path}>
                {fileName(path)}
              </span>
              <Button
                variant="dark"
                className="h-8 w-8 shrink-0 rounded-full p-0"
                onClick={() => onRemove(path)}
                aria-label={`Remove ${fileName(path)}`}
              >
                <Minus size={16} aria-hidden="true" />
              </Button>
            </div>
            <TrimSelector
              video={media === "Video"}
              onLoaded={(seconds) => onVideoLoaded(path, seconds)}
              src={convertFileSrc(path)}
              wave={wave}
              loading={!wave && !errors[path]}
              error={errors[path] ?? null}
              start={range.start}
              end={range.end}
              onChange={(start, end) => onSetRange(path, start, end)}
            />
          </div>
        );
      })}
    </div>
  );
}
