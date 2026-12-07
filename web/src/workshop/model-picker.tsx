import { useId, useRef, useState, type KeyboardEvent } from "react";
import { Machine } from "./machine";
import type { PrinterModel } from "./printers";

/**
 * A select that shows each model's drawing. The chosen id is posted as `model`.
 * Arrow keys move, Enter or Space picks, Escape closes.
 */
export function ModelPicker({
  models,
  initial,
  defaultOpen = false,
}: {
  models: PrinterModel[];
  initial?: string;
  defaultOpen?: boolean;
}) {
  const [chosen, setChosen] = useState(initial ?? models[0]?.id ?? "");
  const [open, setOpen] = useState(defaultOpen);
  const [cursor, setCursor] = useState(0);
  const button = useRef<HTMLButtonElement>(null);
  const label = useId();
  const list = useId();
  const current = models.find((model) => model.id === chosen) ?? models[0];
  if (!current) return null;

  function pick(id: string) {
    setChosen(id);
    setOpen(false);
    button.current?.focus();
  }

  function onKey(event: KeyboardEvent) {
    if (event.key === "Escape") {
      setOpen(false);
      return;
    }
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const start = open ? cursor : models.findIndex((model) => model.id === chosen);
      const step = event.key === "ArrowDown" ? 1 : -1;
      setCursor((start + step + models.length) % models.length);
      setOpen(true);
      return;
    }
    if (open && (event.key === "Enter" || event.key === " ")) {
      event.preventDefault();
      pick(models[cursor].id);
    }
  }

  return (
    <div className="picker">
      <span id={label}>Printer model</span>
      <input type="hidden" name="model" value={current.id} />
      <button
        ref={button}
        type="button"
        className="picker-button"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-labelledby={label}
        aria-controls={list}
        onClick={() => {
          setCursor(Math.max(0, models.findIndex((model) => model.id === chosen)));
          setOpen(!open);
        }}
        onKeyDown={onKey}
      >
        <Machine drawing={current.drawing} size={40} />
        <span>{current.name}</span>
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <path d="M4 6l4 4 4-4" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </button>
      {open ? (
        <ul id={list} role="listbox" aria-labelledby={label} className="picker-list">
          {models.map((model, index) => (
            <li
              key={model.id}
              role="option"
              aria-selected={model.id === current.id}
              className={index === cursor ? "cursor" : undefined}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => pick(model.id)}
            >
              <Machine drawing={model.drawing} size={40} />
              <span>
                <strong>{model.name}</strong>
                <small>{model.description}</small>
              </span>
            </li>
          ))}
        </ul>
      ) : null}
      <span className="hint">
        Sets the drawing on the card. Toolheads and temperatures are read from the printer.
      </span>
    </div>
  );
}
