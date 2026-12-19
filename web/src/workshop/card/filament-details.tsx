import "./filament-details.css";
import { createContext, type ReactNode, useContext } from "react";
import type { PrinterError } from "../data/errors";
import { filamentRows, filamentSummary, slotPlace } from "../data/filament";
import type { Slot } from "../data/printers";
import { type SlotAnswer, type SlotPlace, type SlotUnit, useSlotSpool } from "../data/slot-spool";
import { AssignDialog } from "./assign-dialog";
import { MonitoringDetail } from "./control-access";
import { DetailsHeader, Remaining, Source } from "./details-parts";
import { HoverDetails } from "./hover-details";
import { PlaceMessage } from "./place-message";
import { SlotSpoolBox } from "./slot-spool";
import { useAssigning } from "./use-assigning";

/** Only the filament details need to know whether the enclosing card is monitoring-only. */
export const FilamentMonitoring = createContext<{ onEdit?: () => void } | null>(null);

/**
 * A loaded slot that shows its filament's details when hovered over, focused, or pressed
 * (Figma frames 19 and 19b). A message about the slot comes first in its details (Figma, Printer messages).
 */
export function SlotWithDetails({
  slot,
  printerId,
  unit = {},
  message = null,
  onAssigned,
  reread = 0,
  children,
}: {
  slot: Slot;
  printerId: string;
  unit?: SlotUnit;
  message?: PrinterError | null;
  /** Told each time a spool is assigned, for a slot the card shows from its spool. */
  onAssigned?: () => void;
  /** Changes when the card has read the slot's spool again, so the details do too. */
  reread?: number;
  children: ReactNode;
}) {
  // The dialog is kept here, not in the details, which close when focus moves into it.
  const { assigning, setAssigning, assigned, assignedOne, wrap } = useAssigning();
  const monitoring = useContext(FilamentMonitoring);
  return (
    <span ref={wrap} className="slot-with-details">
      <HoverDetails
        className={slotClass(slot, message)}
        summary={filamentSummary(slot)}
        details={(id) => (
          <FilamentDetails
            key={assigned}
            id={id}
            slot={slot}
            printerId={printerId}
            unit={unit}
            message={message}
            onAssign={monitoring ? undefined : setAssigning}
            again={reread}
          />
        )}
      >
        {children}
      </HoverDetails>
      {assigning && !monitoring ? (
        <AssignDialog
          slot={slot}
          place={assigning}
          title={`Assign a spool to ${slotPlace(slot, unit.name)}`}
          onAssigned={() => {
            assignedOne();
            onAssigned?.();
          }}
          onClose={() => setAssigning(null)}
        />
      ) : null}
    </span>
  );
}

function slotClass(slot: Slot, message: PrinterError | null): string {
  if (!slot.loaded) return "slot empty-slot";
  return message ? `slot loaded flagged ${message.level}` : "slot loaded";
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
  again,
}: {
  id: string;
  slot: Slot;
  printerId: string;
  unit: SlotUnit;
  message: PrinterError | null;
  onAssign?: (place: SlotPlace) => void;
  again: number;
}) {
  const answer = useSlotSpool(slot, printerId, unit, again);
  const monitoring = useContext(FilamentMonitoring);
  return (
    <section
      id={id}
      className="details-panel filament-details"
      aria-label={`Filament in ${slotPlace(slot, unit.name)}`}
    >
      <DetailsHeader slot={slot} place={placeLine(slot, unit, answer)} />
      {message ? <PlaceMessage error={message} /> : null}
      <dl>
        {filamentRows(slot).map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
        {slot.remaining != null ? <Remaining percent={slot.remaining} /> : null}
      </dl>
      <Source filament={slot.filament} />
      <SlotSpoolBox
        slot={slot}
        printerId={printerId}
        unit={unit}
        answer={answer.spool}
        place={answer.place}
        onAssign={onAssign}
      />
      {monitoring ? (
        <MonitoringDetail detail="Filament details are read-only here." onEdit={monitoring.onEdit} />
      ) : null}
    </section>
  );
}
