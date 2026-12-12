import { useEffect, useRef, useState } from "react";
import { Pause, Play, SkipBack, SkipForward } from "lucide-react";
import { formatTime } from "../lib/time";
import { Button } from "./ui/button";

interface Props {
  /// URL the player reads from, or null when no file is chosen.
  src: string | null;
  /// Called with the chosen frame time, in seconds, whenever playback stops or the frame changes.
  onChange: (seconds: number) => void;
}

/// One frame step, in seconds. Most video is 24 to 30 frames per second.
const FRAME_STEP = 1 / 30;

/// A video player for choosing one frame: play and pause, scrub, and step frame by frame.
/// The frame shown when playback stops is the frame that is exported.
export function VideoFramePicker({ src, onChange }: Props) {
  const player = useRef<HTMLVideoElement>(null);
  const [duration, setDuration] = useState(0);
  const [position, setPosition] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [failed, setFailed] = useState(false);

  // A new file starts at the first frame.
  useEffect(() => {
    setDuration(0);
    setPosition(0);
    setPlaying(false);
    setFailed(false);
  }, [src]);

  const seek = (seconds: number) => {
    const video = player.current;
    if (!video) return;
    const clamped = Math.min(Math.max(0, seconds), duration || 0);
    video.currentTime = clamped;
    setPosition(clamped);
    onChange(clamped);
  };

  const toggle = () => {
    const video = player.current;
    if (!video) return;
    if (playing) {
      video.pause();
    } else {
      void video.play().catch(() => setPlaying(false));
    }
  };

  const stepFrame = (direction: 1 | -1) => {
    player.current?.pause();
    seek(position + direction * FRAME_STEP);
  };

  return (
    <div className="space-y-3">
      <p className="text-sm font-medium text-fg">Select a frame</p>
      <video
        ref={player}
        src={src ?? undefined}
        preload="auto"
        playsInline
        onLoadedMetadata={(e) => setDuration(e.currentTarget.duration)}
        onTimeUpdate={(e) => setPosition(e.currentTarget.currentTime)}
        onPlay={() => setPlaying(true)}
        onPause={(e) => {
          setPlaying(false);
          setPosition(e.currentTarget.currentTime);
          onChange(e.currentTarget.currentTime);
        }}
        onEnded={() => setPlaying(false)}
        onError={() => setFailed(true)}
        className="max-h-80 w-full rounded-xl bg-black"
      />
      {failed && (
        <p role="alert" className="text-sm text-danger">
          This video cannot be previewed here. Its codec is missing from the system media plugins; Extract Photo still works, but to preview, install the GStreamer H.264 decoder.
        </p>
      )}

      <div className="flex items-center gap-3">
        <Button
          variant="light"
          className="h-11 w-11 shrink-0 rounded-full p-0"
          disabled={!src || duration === 0}
          onClick={toggle}
          aria-label={playing ? "Pause" : "Play"}
        >
          {playing ? (
            <Pause size={16} aria-hidden="true" fill="currentColor" />
          ) : (
            <Play size={18} aria-hidden="true" fill="currentColor" />
          )}
        </Button>
        <Button
          variant="light"
          className="h-11 w-11 shrink-0 rounded-full p-0"
          disabled={!src || duration === 0}
          onClick={() => stepFrame(-1)}
          aria-label="Previous frame"
        >
          <SkipBack size={16} aria-hidden="true" />
        </Button>
        <Button
          variant="light"
          className="h-11 w-11 shrink-0 rounded-full p-0"
          disabled={!src || duration === 0}
          onClick={() => stepFrame(1)}
          aria-label="Next frame"
        >
          <SkipForward size={16} aria-hidden="true" />
        </Button>
        <input
          type="range"
          aria-label="Frame position"
          min={0}
          max={duration || 0}
          step={0.001}
          value={Math.min(position, duration || 0)}
          disabled={!src || duration === 0}
          onChange={(e) => {
            player.current?.pause();
            seek(Number(e.target.value));
          }}
          className="h-2 flex-1 accent-light"
        />
      </div>

      <div className="flex justify-between text-xs text-muted">
        <span>Frame at {formatTime(position)}</span>
        <span>Length {formatTime(duration)}</span>
      </div>
    </div>
  );
}
