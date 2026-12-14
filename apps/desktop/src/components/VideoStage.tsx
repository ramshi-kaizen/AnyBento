import { useRef, useState, type ReactNode } from "react";
import { Pause, Play } from "lucide-react";
import { Button } from "./ui/button";

interface Props {
  /// URL of the video to show, or null when no video is chosen.
  src: string | null;
  /// Flips the picture the way the export does; the controls stay the right way up.
  flip?: "horizontal" | "vertical";
  /// Drawn over the picture, for tools that select an area of it.
  children?: ReactNode;
}

/// A video preview with a play/pause button below it. Its picture can be flipped.
export function VideoStage({ src, flip, children }: Props) {
  const player = useRef<HTMLVideoElement>(null);
  const [playing, setPlaying] = useState(false);
  const transform = flip === "horizontal" ? "scaleX(-1)" : flip === "vertical" ? "scaleY(-1)" : undefined;

  const toggle = () => {
    const video = player.current;
    if (!video) return;
    if (video.paused) {
      video.play().catch(() => setPlaying(false));
    } else {
      video.pause();
    }
  };

  return (
    <div className="space-y-3">
      <div className="relative mx-auto w-fit max-w-full overflow-hidden rounded-xl bg-black">
        {src ? (
          <video
            ref={player}
            src={src}
            preload="metadata"
            playsInline
            className="block max-h-80 max-w-full"
            style={{ transform }}
            onPlay={() => setPlaying(true)}
            onPause={() => setPlaying(false)}
            onEnded={() => setPlaying(false)}
          />
        ) : (
          <div className="flex h-48 w-96 max-w-full items-center justify-center px-4 text-center text-sm text-white/70">
            Choose a video to see the preview.
          </div>
        )}
        {children}
      </div>
      {src && (
        <div className="flex justify-center">
          <Button
            variant="light"
            className="h-11 w-11 rounded-full p-0"
            onClick={toggle}
            aria-label={playing ? "Pause" : "Play"}
          >
            {playing ? (
              <Pause size={18} aria-hidden="true" fill="currentColor" />
            ) : (
              <Play size={18} aria-hidden="true" fill="currentColor" />
            )}
          </Button>
        </div>
      )}
    </div>
  );
}
