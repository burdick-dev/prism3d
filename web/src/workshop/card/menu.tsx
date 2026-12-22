import { type FocusEvent, type KeyboardEvent, useRef, useState } from "react";

/**
 * The ⋯ button on a card. Escape, moving focus away, or
 * choosing an action closes it, and focus goes back to the ⋯ button so it is never lost.
 */
export function CardMenu({
  name,
  platePrinter,
  defaultOpen = false,
  onEdit,
  onRemove,
  connection,
  shared,
}: {
  name: string;
  platePrinter?: string | undefined;
  defaultOpen?: boolean;
  onEdit?: (() => void) | undefined;
  onRemove?: (() => void) | undefined;
  connection?: { label: string; open: () => void } | undefined;
  shared?: boolean;
}) {
  const [open, setOpen] = useState(defaultOpen);
  const trigger = useRef<HTMLButtonElement>(null);

  function close() {
    setOpen(false);
    trigger.current?.focus();
  }
  function leave(event: FocusEvent<HTMLDivElement>) {
    if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setOpen(false);
  }
  function onKey(event: KeyboardEvent) {
    if (event.key === "Escape" && open) {
      event.stopPropagation();
      close();
    }
  }
  function choose(action: () => void) {
    close();
    action();
  }

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: blur and Escape are handled once for the trigger and its buttons.
    <div className="card-menu" onBlur={leave} onKeyDown={onKey}>
      <button
        ref={trigger}
        type="button"
        className="icon-button"
        aria-label={`Actions for ${name}`}
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
          <circle cx="3" cy="8" r="1.4" fill="currentColor" />
          <circle cx="8" cy="8" r="1.4" fill="currentColor" />
          <circle cx="13" cy="8" r="1.4" fill="currentColor" />
        </svg>
      </button>
      {open ? (
        <ul aria-label={`Actions for ${name}`}>
          {onEdit && (
            <li>
              <button type="button" onClick={() => choose(onEdit)}>
                {shared ? "Edit PrusaLink" : "Edit printer"}
              </button>
            </li>
          )}
          {platePrinter && (
            <li>
              <a href={`/plate-check/${platePrinter}`}>Plate check</a>
            </li>
          )}
          {connection && (
            <li>
              <button type="button" onClick={() => choose(connection.open)}>
                {connection.label}
              </button>
            </li>
          )}
          {onRemove && (
            <li>
              <button type="button" className="danger-text" onClick={() => choose(onRemove)}>
                {shared ? "Remove PrusaLink" : "Remove printer"}
              </button>
            </li>
          )}
        </ul>
      ) : null}
    </div>
  );
}
