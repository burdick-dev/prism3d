import { type FocusEvent, type KeyboardEvent, type ReactNode, useId, useRef, useState } from "react";
import "./picker.css";

const steps: Record<string, number> = { ArrowDown: 1, ArrowUp: -1 };

export type PickerItem = { id: string; title: string; detail?: string; art?: ReactNode };

/**
 * A select-only combobox whose options can carry a description and a picture. When `name` is
 * set, the chosen id is posted with the form. Focus stays on the combobox: arrow keys move the
 * active option, Enter or Space picks it, and Escape or leaving the field closes the list.
 */
export function Picker({
  label,
  name,
  items,
  value,
  onChange,
  hint,
  defaultOpen = false,
}: {
  label: string;
  name?: string;
  items: PickerItem[];
  value: string;
  onChange: (id: string) => void;
  hint?: string;
  defaultOpen?: boolean;
}) {
  const [open, setOpen] = useState(defaultOpen);
  const index = Math.max(
    0,
    items.findIndex((item) => item.id === value),
  );
  const [cursor, setCursor] = useState(index);
  const combobox = useRef<HTMLButtonElement>(null);
  const labelId = useId();
  const list = useId();
  const current = items[index];
  if (!current) return null;
  const optionId = (at: number) => `${list}-option-${at}`;

  function show() {
    setCursor(index);
    setOpen(true);
  }
  function pick(at: number) {
    const item = items[at];
    if (item) onChange(item.id);
    setOpen(false);
    combobox.current?.focus();
  }
  function onKey(event: KeyboardEvent) {
    const step = steps[event.key];
    if (step) {
      event.preventDefault();
      return open ? setCursor((cursor + step + items.length) % items.length) : show();
    }
    if (open) closeOrPick(event);
  }
  function closeOrPick(event: KeyboardEvent) {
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
      <span id={labelId}>{label}</span>
      {name ? <input type="hidden" name={name} value={current.id} /> : null}
      <button
        ref={combobox}
        type="button"
        role="combobox"
        className={current.art ? "picker-button" : "picker-button plain"}
        aria-labelledby={labelId}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={list}
        aria-activedescendant={open ? optionId(cursor) : undefined}
        onClick={() => (open ? setOpen(false) : show())}
        onKeyDown={onKey}
      >
        {current.art}
        <span>{current.title}</span>
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <path d="M4 6l4 4 4-4" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </button>
      {open ? (
        <div id={list} role="listbox" aria-labelledby={labelId} className="picker-list" tabIndex={-1}>
          {items.map((item, at) => (
            // biome-ignore lint/a11y/useKeyWithClickEvents: keys go to the combobox, which moves aria-activedescendant.
            // biome-ignore lint/a11y/useFocusableInteractive: options are never focused; the combobox keeps focus.
            <div
              key={item.id}
              id={optionId(at)}
              role="option"
              aria-selected={item.id === current.id}
              className={[at === cursor ? "cursor" : "", item.art ? "" : "plain"].join(" ").trim() || undefined}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => pick(at)}
            >
              {item.art}
              <span>
                <strong>{item.title}</strong>
                {item.detail ? <small>{item.detail}</small> : null}
              </span>
            </div>
          ))}
        </div>
      ) : null}
      {hint ? <span className="hint">{hint}</span> : null}
    </div>
  );
}
