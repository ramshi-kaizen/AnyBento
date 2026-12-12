import { useEffect, useRef, useState, type PointerEvent } from "react";
import { Play, Square } from "lucide-react";
import type { Waveform } from "../lib/types";
import { formatTime } from "../lib/time";
import { Button } from "./ui/button";

interface Props {
  /// URL the preview player reads from, or null when no file is chosen.
  src: string | null;
  wave: Waveform | null;
  loading: boolean;
  error: string | null;
  start: number;
  end: number;
  onChange: (start: number, end: number) => void;
  /// Point mode: one handle picks a split point instead of a range.
  point?: boolean;
  /// Video mode: the preview shows the picture, and the length is reported when it loads.
  video?: boolean;
  onLoaded?: (seconds: number) => void;
}

/// Shortest selection the handles allow, in seconds.
const MIN_LENGTH = 0.05;

/// Waveform with draggable start and end handles, a playhead that follows the
/// preview, and a play/stop button. In point mode only the start handle is shown.
export function TrimSelector({
  src,
  wave,
  loading,
  error,
  start,
  end,
  onChange,
  point = false,
  video = false,
  onLoaded,
}: Props) {
  const track = useRef<HTMLDivElement>(null);
  // Audio or video, whichever the preview is; both are media elements.
  const audio = useRef<HTMLMediaElement>(null);
  const dragging = useRef<"start" | "end" | null>(null);
  const [playing, setPlaying] = useState(false);
  const [videoError, setVideoError] = useState<string | null>(null);
  /// Where the playhead is, in seconds; null hides it.
  const [position, setPosition] = useState<number | null>(null);
  const duration = wave?.duration ?? 0;

  const percentAt = (seconds: number) => (duration > 0 ? (seconds / duration) * 100 : 0);

  // A new file starts with the preview stopped and the playhead hidden.
  useEffect(() => {
    setPlaying(false);
    setPosition(null);
    setVideoError(null);
  }, [src]);

  // In point mode the picture shows the chosen point whenever it changes, including the default.
  // Seeks wait for the one in flight to finish, so a fast drag does not make the picture blink.
  // The picture follows the handle being dragged: the split point, or either end of a range.
  const seekTarget = useRef(start);
  seekTarget.current = point || dragging.current !== "end" ? start : end;
  const seekToPoint = () => {
    const player = audio.current;
    if (!video || !player || playing) return;
    if (player.seeking || Math.abs(player.currentTime - seekTarget.current) <= 0.05) return;
    player.currentTime = seekTarget.current;
  };
  useEffect(() => {
    if (!video || playing) return;
    if (point) setPosition(start);
    seekToPoint();
  }, [point, video, start, end, src, playing]);

  // Moves the playhead every frame while playing, and ends at the selection's end.
  useEffect(() => {
    if (!playing) return;
    let frame = 0;
    const tick = () => {
      const player = audio.current;
      if (!player) return;
      if (player.currentTime >= end) {
        player.pause();
        setPosition(end);
        return;
      }
      setPosition(player.currentTime);
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [playing, end]);

  const timeAt = (clientX: number) => {
    const box = track.current?.getBoundingClientRect();
    if (!box || box.width === 0) return 0;
    const ratio = Math.min(1, Math.max(0, (clientX - box.left) / box.width));
    return ratio * duration;
  };

  const onMove = (event: PointerEvent<HTMLDivElement>) => {
    if (!dragging.current) return;
    const seconds = timeAt(event.clientX);
    if (point) {
      onChange(seconds, end);
      // Show the picture at the point being dragged, and move the playhead there.
    } else if (dragging.current === "start") {
      onChange(Math.min(seconds, end - MIN_LENGTH), end);
    } else {
      onChange(start, Math.max(seconds, start + MIN_LENGTH));
    }
  };

  const beginDrag = (which: "start" | "end") => (event: PointerEvent<HTMLDivElement>) => {
    dragging.current = which;
    event.currentTarget.setPointerCapture(event.pointerId);
  };

  const endDrag = () => {
    dragging.current = null;
  };

  /// Play from the start of the selection, or stop and go back to its start.
  const toggle = () => {
    const player = audio.current;
    if (!player) return;
    if (playing) {
      stop();
      return;
    }
    if (player.currentTime < start || player.currentTime >= end) {
      player.currentTime = start;
    }
    setPosition(player.currentTime);
    player
      .play()
      .then(() => setPlaying(true))
      .catch(() => setPlaying(false));
  };

  const stop = () => {
    const player = audio.current;
    if (player) {
      player.pause();
      player.currentTime = start;
    }
    setPlaying(false);
    setPosition(start);
  };

  const bars = wave?.peaks ?? [];
  const ready = wave !== null && duration > 0;

  return (
    <div className="space-y-3">
      {video && (
        <div className="relative flex aspect-video max-h-72 w-full items-center justify-center overflow-hidden rounded-xl bg-black">
          {src ? (
            <video
              ref={(el) => {
                audio.current = el;
              }}
              src={src}
              preload="metadata"
              playsInline
              onLoadedMetadata={(e) => {
                setVideoError(null);
                onLoaded?.(e.currentTarget.duration);
              }}
              onSeeked={seekToPoint}
              onError={() => setVideoError("This video could not be played. Check that its codec is installed.")}
              onPause={() => setPlaying(false)}
              onEnded={() => setPlaying(false)}
              className="h-full w-full object-contain"
            />
          ) : (
            <p className="px-4 text-center text-sm text-white/70">Choose a video to see its preview.</p>
          )}
          {videoError && (
            <p className="absolute px-4 text-center text-sm text-white">{videoError}</p>
          )}
        </div>
      )}

      <div className="flex items-center gap-3">
        <Button
          variant="light"
          className="h-11 w-11 shrink-0 rounded-full p-0"
          disabled={!ready || !src}
          onClick={toggle}
          aria-label={playing ? "Stop" : "Play selection"}
        >
          {playing ? (
            <Square size={16} aria-hidden="true" fill="currentColor" />
          ) : (
            <Play size={18} aria-hidden="true" fill="currentColor" />
          )}
        </Button>

        <div
          ref={track}
          className="relative h-20 min-w-0 flex-1 touch-none select-none overflow-hidden rounded-xl bg-page"
          onPointerMove={onMove}
          onPointerUp={endDrag}
          onPointerCancel={endDrag}
        >
          {ready && !point && (
            <div
              className="absolute inset-y-0 bg-light/90"
              style={{ left: `${percentAt(start)}%`, width: `${percentAt(end) - percentAt(start)}%` }}
            />
          )}
          <div className="relative flex h-full items-center gap-px px-2">
            {bars.map((peak, index) => {
              const seconds = ((index + 0.5) / bars.length) * duration;
              const inside = !point && seconds >= start && seconds <= end;
              return (
                <span
                  key={index}
                  className={`min-w-px flex-1 rounded-full ${inside ? "bg-dark" : "bg-muted/60"}`}
                  style={{ height: `${Math.max(6, peak * 100)}%` }}
                />
              );
            })}
          </div>
          {ready && (
            <>
              <div
                role="slider"
                aria-label={point ? "Split point" : "Start of selection"}
                aria-valuemin={0}
                aria-valuemax={duration}
                aria-valuenow={start}
                onPointerDown={beginDrag("start")}
                className="absolute inset-y-0 z-10 w-3 -translate-x-1/2 cursor-ew-resize"
                style={{ left: `${percentAt(start)}%` }}
              >
                <span className="mx-auto block h-full w-1 rounded-full bg-blue" />
              </div>
              {!point && (
                <div
                  role="slider"
                  aria-label="End of selection"
                  aria-valuemin={0}
                  aria-valuemax={duration}
                  aria-valuenow={end}
                  onPointerDown={beginDrag("end")}
                  className="absolute inset-y-0 z-10 w-3 -translate-x-1/2 cursor-ew-resize"
                  style={{ left: `${percentAt(end)}%` }}
                >
                  <span className="mx-auto block h-full w-1 rounded-full bg-blue" />
                </div>
              )}
            </>
          )}
          {ready && position !== null && (
            <div
              aria-hidden="true"
              className="pointer-events-none absolute inset-y-0 z-20 w-0.5 bg-white shadow-[0_0_4px_rgba(0,0,0,0.6)]"
              style={{ left: `${percentAt(Math.min(position, duration))}%` }}
            />
          )}
          {!ready && (
            <p className="absolute inset-0 flex items-center justify-center px-4 text-center text-sm text-muted">
              {error ??
                (loading
                  ? video
                    ? "Loading the video…"
                    : "Reading the waveform…"
                  : "Choose a file to see its waveform.")}
            </p>
          )}
        </div>
      </div>

      {point ? (
        <div className="flex justify-between text-xs text-muted">
          <span>First part {formatTime(start)}</span>
          <span>Second part {formatTime(Math.max(0, duration - start))}</span>
        </div>
      ) : (
        <div className="flex justify-between text-xs text-muted">
          <span>Start {formatTime(start)}</span>
          <span>Length {formatTime(Math.max(0, end - start))}</span>
          <span>End {formatTime(end)}</span>
        </div>
      )}

      {!video && src && (
        <audio
          ref={audio}
          src={src}
          preload="metadata"
          onPause={() => setPlaying(false)}
          onEnded={() => setPlaying(false)}
          className="hidden"
        />
      )}
    </div>
  );
}
