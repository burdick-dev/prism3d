import { type FocusEvent, type KeyboardEvent, useId, useRef, useState } from "react";
import { Machine } from "./machine";
import type { PrinterModel } from "./printers";

/**
 * A select-only combobox that shows each model's drawing. The chosen id is posted as `model`.
 * Focus stays on the combobox; arrow keys move the active option, Enter or Space picks it,
 * Escape or leaving the field closes the list.
 */
export function ModelPicker({
  models,
  initial,
  defaultOpen = false,
  onChange,
}: {
  models: PrinterModel[];
  initial?: string;
  /** Called with the model a person picks. */
  onChange?: (model: PrinterModel) => void;
  defaultOpen?: boolean;
}) {
  const [chosen, setChosen] = useState(initial ?? models[0]?.id ?? "");
  const [open, setOpen] = useState(defaultOpen);
  const [cursor, setCursor] = useState(() =>
    Math.max(
      0,
      models.findIndex((model) => model.id === chosen),
    ),
  );
  const combobox = useRef<HTMLButtonElement>(null);
  const label = useId();
  const list = useId();
  const current = models.find((model) => model.id === chosen) ?? models[0];
  if (!current) return null;
  const optionId = (index: number) => `${list}-option-${index}`;

  function show() {
    setCursor(
      Math.max(
        0,
        models.findIndex((model) => model.id === current.id),
      ),
    );
    setOpen(true);
  }
  function pick(index: number) {
    setChosen(models[index].id);
    onChange?.(models[index]);
    setOpen(false);
    combobox.current?.focus();
  }
  function move(step: number) {
    if (!open) return show();
    setCursor((cursor + step + models.length) % models.length);
  }
  function onKey(event: KeyboardEvent) {
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (step) {
      event.preventDefault();
      return move(step);
    }
    if (!open) return;
    if (event.key === "Escape") {
      event.stopPropagation();
      setOpen(false);
    } else if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      pick(cursor);
    }
  }
  function leave(event: FocusEvent<HTMLDivElement>) {
    if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setOpen(false);
  }

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: closing on blur covers the combobox and its list together.
    <div className="picker" onBlur={leave}>
      <span id={label}>Printer model</span>
      <input type="hidden" name="model" value={current.id} />
      <button
        ref={combobox}
        type="button"
        role="combobox"
        className="picker-button"
        aria-labelledby={label}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={list}
        aria-activedescendant={open ? optionId(cursor) : undefined}
        onClick={() => (open ? setOpen(false) : show())}
        onKeyDown={onKey}
      >
        <Machine drawing={current.drawing} size={40} />
        <span>{current.name}</span>
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <path d="M4 6l4 4 4-4" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </button>
      {open ? (
        <div id={list} role="listbox" aria-labelledby={label} className="picker-list" tabIndex={-1}>
          {models.map((model, index) => (
            // biome-ignore lint/a11y/useKeyWithClickEvents: keys go to the combobox, which moves aria-activedescendant.
            // biome-ignore lint/a11y/useFocusableInteractive: options are never focused; the combobox keeps focus.
            <div
              key={model.id}
              id={optionId(index)}
              role="option"
              aria-selected={model.id === current.id}
              className={index === cursor ? "cursor" : undefined}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => pick(index)}
            >
              <Machine drawing={model.drawing} size={40} />
              <span>
                <strong>{model.name}</strong>
                <small>{model.description}</small>
              </span>
            </div>
          ))}
        </div>
      ) : null}
      <span className="hint">Sets the drawing on the card. Toolheads and temperatures are read from the printer.</span>
    </div>
  );
}
