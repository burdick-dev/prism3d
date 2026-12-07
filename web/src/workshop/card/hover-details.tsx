import "./hover-details.css";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";

/** Milliseconds the details wait after the pointer leaves the trigger. */
const closeDelay = 150;

/**
 * A button that shows details above it when hovered over, focused, or pressed: a filament slot,
 * a nozzle in the rack, or a nozzle's temperature tile. Pressing only opens them, since a mouse
 * has already opened them by hovering. Escape, or leaving both the button and the details,
 * closes them, and opening announces `summary` to screen readers.
 */
export function HoverDetails({
  className,
  summary,
  details,
  children,
}: {
  /** The button's class, so it keeps the look of the tile it replaces. */
  className: string;
  summary: string;
  /** The details, given the id the button points to. */
  details: (id: string) => ReactNode;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const id = useId();
  const wrap = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  /** Leaving the button closes the details after a moment, so the pointer can cross onto them. */
  const leaving = useRef<ReturnType<typeof setTimeout>>(undefined);
  const stay = () => clearTimeout(leaving.current);
  const inside = (target: EventTarget | null) => target instanceof Node && !!wrap.current?.contains(target);
  useEffect(() => {
    if (!open) return;
    // While open, the details close when the pointer or focus moves elsewhere, or on Escape.
    const away = (event: Event) => {
      if (inside(event.target)) stay();
      else setOpen(false);
    };
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      // Focus first: the button opens on focus, and the close after it must be the last word.
      button.current?.focus();
      setOpen(false);
    };
    document.addEventListener("mouseover", away);
    document.addEventListener("focusin", away);
    document.addEventListener("keydown", closeOnEscape);
    return () => {
      document.removeEventListener("mouseover", away);
      document.removeEventListener("focusin", away);
      document.removeEventListener("keydown", closeOnEscape);
      stay();
    };
  }, [open]);
  return (
    <div ref={wrap} className="hover-wrap">
      <button
        ref={button}
        type="button"
        className={className}
        aria-expanded={open}
        aria-controls={id}
        onMouseEnter={() => {
          stay();
          setOpen(true);
        }}
        onMouseLeave={() => {
          leaving.current = setTimeout(() => setOpen(false), closeDelay);
        }}
        onFocus={() => setOpen(true)}
        onClick={() => setOpen(true)}
      >
        {children}
      </button>
      {open ? (
        // The popover's padding bridges the gap above the button, so the pointer can reach it.
        <div className="hover-popover">{details(id)}</div>
      ) : null}
      <span className="visually-hidden" aria-live="polite">
        {open ? summary : ""}
      </span>
    </div>
  );
}
