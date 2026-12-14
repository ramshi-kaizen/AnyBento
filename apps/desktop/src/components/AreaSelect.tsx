import { useRef, type PointerEvent } from "react";

/// A rectangle as percentages of the picture: its top-left corner and its size.
export interface Area {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface Props {
  area: Area;
  onChange: (area: Area) => void;
}

const clamp = (value: number) => Math.min(100, Math.max(0, value));

/// Drag across a picture to draw the rectangle that the tool works on.
/// Place it inside a relatively positioned box that holds the picture.
export function AreaSelect({ area, onChange }: Props) {
  // Where the drag began. A ref, so it survives the re-renders that each move causes.
  const anchor = useRef<{ x: number; y: number } | null>(null);

  const pointAt = (event: PointerEvent<HTMLDivElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    return {
      x: clamp(((event.clientX - box.left) / box.width) * 100),
      y: clamp(((event.clientY - box.top) / box.height) * 100),
    };
  };

  const onDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    const start = pointAt(event);
    anchor.current = start;
    onChange({ x: start.x, y: start.y, w: 0, h: 0 });
  };

  const onMove = (event: PointerEvent<HTMLDivElement>) => {
    const start = anchor.current;
    if (!start) return;
    const point = pointAt(event);
    onChange({
      x: Math.min(start.x, point.x),
      y: Math.min(start.y, point.y),
      w: Math.abs(point.x - start.x),
      h: Math.abs(point.y - start.y),
    });
  };

  const onUp = () => {
    anchor.current = null;
  };

  return (
    <div
      className="absolute inset-0 cursor-crosshair touch-none select-none"
      onPointerDown={onDown}
      onPointerMove={onMove}
      onPointerUp={onUp}
      onPointerCancel={onUp}
    >
      {area.w > 0 && area.h > 0 && (
        <div
          className="pointer-events-none absolute border-2 border-dashed border-blue bg-blue/30"
          style={{ left: `${area.x}%`, top: `${area.y}%`, width: `${area.w}%`, height: `${area.h}%` }}
        />
      )}
    </div>
  );
}
