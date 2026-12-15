import "./filament-details.css";
import { type ReactNode, useEffect, useRef, useState } from "react";
import type { PrinterError } from "../data/errors";
import { filamentRows, filamentSummary, filamentTitle, slotPlace, textOn } from "../data/filament";
import type { Slot } from "../data/printers";
import { type SlotAnswer, type SlotPlace, type SlotUnit, useSlotSpool } from "../data/slot-spool";
import { AssignDialog } from "./assign-dialog";
import { HoverDetails } from "./hover-details";
import { PlaceMessage } from "./place-message";
import { SlotSpoolBox } from "./slot-spool";

const database = "https://openfilamentdatabase.org";
/**
 * A loaded slot that shows its filament's details when hovered over, focused, or pressed
 * (Figma frames 19 and 19b). A message about the slot comes first in its details (Figma, Printer messages).
 */
export function SlotWithDetails({
  slot,
  printerId,
  unit = {},
  message = null,
  children,
}: {
  slot: Slot;
  printerId: string;
  unit?: SlotUnit;
  message?: PrinterError | null;
  children: ReactNode;
}) {
  // The dialog is kept here, not in the details, which close when focus moves into it.
  const [assigning, setAssigning] = useState<SlotPlace | null>(null);
  // Counts the spools assigned here, so the details read their answer again.
  const [assigned, setAssigned] = useState(0);
  const wrap = useRef<HTMLSpanElement>(null);
  // The details closed when focus moved into the dialog; focus goes back to the slot once the
  // dialog is gone, however it closed, since a modal dialog keeps the slot inert until then.
  const was = useRef(false);
  useEffect(() => {
    if (assigning) was.current = true;
    else if (was.current) {
      was.current = false;
      wrap.current?.querySelector<HTMLButtonElement>("button.slot")?.focus();
    }
  }, [assigning]);
  const close = () => setAssigning(null);
  return (
    <span ref={wrap} className="slot-with-details">
      <HoverDetails
        className={message ? `slot loaded flagged ${message.level}` : "slot loaded"}
        summary={filamentSummary(slot)}
        details={(id) => (
          <FilamentDetails
            key={assigned}
            id={id}
            slot={slot}
            printerId={printerId}
            unit={unit}
            message={message}
            onAssign={setAssigning}
          />
        )}
      >
        {children}
      </HoverDetails>
      {assigning ? (
        <AssignDialog
          slot={slot}
          place={assigning}
          title={`Assign a spool to ${slotPlace(slot, unit.name)}`}
          onAssigned={() => setAssigned((count) => count + 1)}
          onClose={close}
        />
      ) : null}
    </span>
  );
}

/**
 * "Position 3 · H2D Workshop A" or "H2D Workshop External left" once the filament service names
 * the slot's place, or the slot as the printer names it.
 */
function placeLine(slot: Slot, unit: SlotUnit, answer: SlotAnswer): string {
  const place = answer.place;
  if (!place) return slotPlace(slot, unit.name);
  return place.position === null ? place.name : `Position ${place.position} · ${place.name}`;
}

function FilamentDetails({
  id,
  slot,
  printerId,
  unit,
  message,
  onAssign,
}: {
  id: string;
  slot: Slot;
  printerId: string;
  unit: SlotUnit;
  message: PrinterError | null;
  onAssign: (place: SlotPlace) => void;
}) {
  const filament = slot.filament;
  const answer = useSlotSpool(slot, printerId, unit);
  return (
    <section
      id={id}
      className="details-panel filament-details"
      aria-label={`Filament in ${slotPlace(slot, unit.name)}`}
    >
      <header
        className={slot.color ? textOn(slot.color) : undefined}
        style={slot.color ? { background: slot.color } : undefined}
      >
        <h4>{filamentTitle(slot)}</h4>
        {filament?.brand ? <span className="brand">{filament.brand}</span> : null}
        <p>{placeLine(slot, unit, answer)}</p>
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
      {filament?.cataloged ? (
        <p className="source">
          Details from the{" "}
          <a href={database} target="_blank" rel="noreferrer">
            Open Filament Database
          </a>
          .
        </p>
      ) : null}
      <SlotSpoolBox
        slot={slot}
        printerId={printerId}
        unit={unit}
        answer={answer.spool}
        place={answer.place}
        onAssign={onAssign}
      />
    </section>
  );
}
