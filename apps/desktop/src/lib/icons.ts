import {
  Archive,
  ArrowRightFromLine,
  Box,
  CircleDot,
  FileDown,
  Film,
  Frame,
  Image as ImageIcon,
  Link,
  Maximize2,
  Minimize2,
  PlayCircle,
  RefreshCw,
  Scissors,
  type LucideIcon,
} from "lucide-react";

/// Icon keys the backend sends in each descriptor, mapped to Lucide icons.
const ICONS: Record<string, LucideIcon> = {
  "refresh-cw": RefreshCw,
  "maximize-2": Maximize2,
  "minimize-2": Minimize2,
  frame: Frame,
  image: ImageIcon,
  "play-circle": PlayCircle,
  scissors: Scissors,
  link: Link,
  "file-down": FileDown,
  box: Box,
  archive: Archive,
  "circle-dot": CircleDot,
  "arrow-right-from-line": ArrowRightFromLine,
  film: Film,
};

export function iconFor(key: string): LucideIcon {
  return ICONS[key] ?? Box;
}
