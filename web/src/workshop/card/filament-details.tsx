import "./filament-details.css";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { filamentRows, filamentSummary, filamentTitle, slotPlace, textOn } from "../data/filament";
import type { Slot } from "../data/printers";

const database = "https://openfilamentdatabase.org";
/** Milliseconds the details wait after the pointer leaves the slot. */
const closeDelay = 150;

/**
 * A loaded slot that shows its filament's details when hovered over, focused, or pressed
 * (Figma frame 19). Pressing only opens them, since a mouse has already opened them by hovering;
 * Escape, or leaving both the slot and the details, closes them. Opening announces a short
 * summary to screen readers.
 */
export function SlotWithDetails({ slot, unit, children }: { slot: Slot; unit?: string; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  const id = useId();
  const wrap = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  /** Leaving the slot closes the details after a moment, so the pointer can cross onto them. */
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
      // Focus first: the slot opens on focus, and the close after it must be the last word.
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
    <div ref={wrap} className="slot-wrap">
      <button
        ref={button}
        type="button"
        className="slot loaded"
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
        // The popover's padding bridges the gap above the slot, so the pointer can reach the link.
        <div className="filament-popover">
          <FilamentDetails id={id} slot={slot} unit={unit} />
        </div>
      ) : null}
      <span className="visually-hidden" aria-live="polite">
        {open ? filamentSummary(slot) : ""}
      </span>
    </div>
  );
}

function FilamentDetails({ id, slot, unit }: { id: string; slot: Slot; unit?: string }) {
  const filament = slot.filament;
  return (
    <section id={id} className="filament-details" aria-label={`Filament in ${slotPlace(slot, unit)}`}>
      <header className={textOn(slot.color)} style={slot.color ? { background: slot.color } : undefined}>
        <h4>{filamentTitle(slot)}</h4>
        {filament?.brand ? <span className="brand">{filament.brand}</span> : null}
        <p>{slotPlace(slot, unit)}</p>
      </header>
      <dl>
        {filamentRows(slot).map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
        {slot.remaining != null ? (
          <div className="left">
            <dt>Remaining</dt>
            <dd>{Math.round(slot.remaining)}%</dd>
            <b aria-hidden="true">
              <b style={{ width: `${Math.round(slot.remaining)}%` }} />
            </b>
          </div>
        ) : null}
      </dl>
      {filament?.catalogued ? (
        <p className="source">
          Details from the{" "}
          <a href={database} target="_blank" rel="noreferrer">
            Open Filament Database
          </a>
          .
        </p>
      ) : null}
      <p className="spool">No spool linked. Spool management comes later.</p>
    </section>
  );
}
