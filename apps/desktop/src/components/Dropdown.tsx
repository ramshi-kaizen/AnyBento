import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { ChevronDown } from "lucide-react";
import type { SelectOption } from "../lib/types";

interface Props {
  id: string;
  value: string;
  options: SelectOption[];
  onChange: (value: string) => void;
}

/// A dropdown whose list is drawn by the app, so it is white in every webview.
/// The native select popup is drawn by the system and cannot be restyled here.
export function Dropdown({ id, value, options, onChange }: Props) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const selected = options.find((option) => option.value === value);

  // Closes the list on a click outside it or on Escape.
  useEffect(() => {
    if (!open) return;
    const onPointer = (event: MouseEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onPointer);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onPointer);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  const choose = (next: string) => {
    onChange(next);
    setOpen(false);
  };

  const onItemKey = (event: KeyboardEvent<HTMLLIElement>, next: string) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      choose(next);
    }
  };

  return (
    <div ref={root} className="relative">
      <button
        id={id}
        type="button"
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => setOpen((current) => !current)}
        className="flex h-11 w-full items-center justify-between gap-2 rounded-xl bg-page px-4 text-left text-sm text-fg ring-1 ring-line focus:outline-none focus:ring-2 focus:ring-blue"
      >
        <span className="truncate">{selected?.label ?? value}</span>
        <ChevronDown size={16} aria-hidden="true" className="shrink-0 text-muted" />
      </button>
      {open && (
        <ul
          role="listbox"
          className="absolute left-0 right-0 z-50 mt-1 max-h-72 overflow-auto rounded-xl border border-gray-200 bg-white py-1 text-sm text-gray-900 shadow-lg"
        >
          {options.map((option) => {
            const isSelected = option.value === value;
            return (
              <li
                key={option.value}
                role="option"
                aria-selected={isSelected}
                tabIndex={0}
                onClick={() => choose(option.value)}
                onKeyDown={(event) => onItemKey(event, option.value)}
                className={`cursor-pointer px-4 py-2 hover:bg-gray-100 focus:bg-gray-100 focus:outline-none ${
                  isSelected ? "bg-gray-100 font-semibold" : ""
                }`}
              >
                {option.label}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
