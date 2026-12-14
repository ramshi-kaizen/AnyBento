interface Props {
  /// URL of the video to preview, or null when no video is chosen.
  video: string | null;
  /// URL of the watermark image, or null when none is chosen.
  image: string | null;
  /// Image width as a percentage of the video width.
  size: number;
  /// Image position as percentages of the free space, from its top-left corner.
  x: number;
  y: number;
}

/// Plays the chosen video with the watermark image laid over it. The image moves with
/// the X and Y sliders in the same way the export places it.
export function WatermarkPreview({ video, image, size, x, y }: Props) {
  return (
    <div className="space-y-3">
      <p className="text-sm font-medium text-fg">Preview</p>
      <div className="relative mx-auto w-fit max-w-full overflow-hidden rounded-xl bg-black">
        {video ? (
          <video src={video} controls preload="metadata" className="block max-h-80 max-w-full" />
        ) : (
          <div className="flex h-48 w-96 max-w-full items-center justify-center px-4 text-center text-sm text-white/70">
            Choose a video to see the preview.
          </div>
        )}
        {image && (
          <img
            src={image}
            alt=""
            aria-hidden="true"
            className="pointer-events-none absolute"
            style={{
              left: `${x}%`,
              top: `${y}%`,
              width: `${size}%`,
              transform: `translate(-${x}%, -${y}%)`,
            }}
          />
        )}
      </div>
    </div>
  );
}
