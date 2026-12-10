import "./filament-details.css";
import type { ReactNode } from "react";
import type { PrinterError } from "../data/errors";
import { filamentRows, filamentSummary, filamentTitle, slotPlace, textOn } from "../data/filament";
import type { Slot } from "../data/printers";
import { HoverDetails } from "./hover-details";
import { PlaceMessage } from "./place-message";

const database = "https://openfilamentdatabase.org";
/**
 * A loaded slot that shows its filament's details when hovered over, focused, or pressed
 * (Figma frame 19). A message about the slot comes first in its details (Figma, Printer messages).
 */
export function SlotWithDetails({
  slot,
  unit,
  message = null,
  children,
}: {
  slot: Slot;
  unit?: string;
  message?: PrinterError | null;
  children: ReactNode;
}) {
  return (
    <HoverDetails
      className={message ? `slot loaded flagged ${message.level}` : "slot loaded"}
      summary={filamentSummary(slot)}
      details={(id) => <FilamentDetails id={id} slot={slot} unit={unit} message={message} />}
    >
      {children}
    </HoverDetails>
  );
}

function FilamentDetails({
  id,
  slot,
  unit,
  message,
}: {
  id: string;
  slot: Slot;
  unit?: string;
  message: PrinterError | null;
}) {
  const filament = slot.filament;
  return (
    <section id={id} className="details-panel filament-details" aria-label={`Filament in ${slotPlace(slot, unit)}`}>
      <header
        className={slot.color ? textOn(slot.color) : undefined}
        style={slot.color ? { background: slot.color } : undefined}
      >
        <h4>{filamentTitle(slot)}</h4>
        {filament?.brand ? <span className="brand">{filament.brand}</span> : null}
        <p>{slotPlace(slot, unit)}</p>
      </header>
      {message ? <PlaceMessage error={message} /> : null}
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
