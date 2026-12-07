import { useState, type FocusEvent } from "react";

/** The ⋯ button on a card. Escape or moving focus away closes it. */
export function CardMenu({
  name,
  defaultOpen = false,
  onEdit,
  onRemove,
}: {
  name: string;
  defaultOpen?: boolean;
  onEdit: () => void;
  onRemove: () => void;
}) {
  const [open, setOpen] = useState(defaultOpen);
  function leave(event: FocusEvent<HTMLDivElement>) {
    if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setOpen(false);
  }
  function choose(action: () => void) {
    setOpen(false);
    action();
  }
  return (
    <div className="card-menu" onBlur={leave} onKeyDown={(event) => event.key === "Escape" && setOpen(false)}>
      <button
        type="button"
        className="icon-button"
        aria-label={`Actions for ${name}`}
        aria-haspopup="menu"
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
        <ul role="menu" aria-label={`Actions for ${name}`}>
          <li role="none">
            <button type="button" role="menuitem" onClick={() => choose(onEdit)}>
              Edit printer
            </button>
          </li>
          <li role="none">
            <button type="button" role="menuitem" className="danger" onClick={() => choose(onRemove)}>
              Remove printer
            </button>
          </li>
        </ul>
      ) : null}
    </div>
  );
}
