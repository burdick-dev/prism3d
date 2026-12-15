import { useCallback, useEffect, useState } from "react";
import type { PrinterError } from "../data/errors";
import type { Slot } from "../data/printers";
import { type SlotAnswer, type SlotUnit, useSlotSpool } from "../data/slot-spool";
import { SlotWithDetails } from "./filament-details";
import { SlotContent } from "./slot-content";

/** How often a held slot reads which spool is in it again. */
const REREAD_MS = 30_000;

/**
 * An external holder its printer reports empty, which it cannot tell from one with a spool in it
 * (a Prusa printer): empty until you assign a spool, then that spool.
 */
export function HeldSlot({
  slot,
  printerId,
  unit,
  message,
}: {
  slot: Slot;
  printerId: string;
  unit?: SlotUnit;
  message: PrinterError | null;
}) {
  const [again, refresh] = useReread();
  const answer = useSlotSpool(slot, printerId, unit ?? {}, again);
  const shown = heldAs(slot, answer);
  const content = <SlotContent slot={shown} message={message} />;
  if (answer.spool.state === "unread") {
    return (
      <p className="slot empty-slot">
        {content}
        <button type="button" className="text-link" onClick={refresh}>
          Try again
        </button>
      </p>
    );
  }
  if (!shown.loaded && !answer.place) return <p className="slot empty-slot">{content}</p>;
  return (
    <SlotWithDetails
      slot={shown}
      printerId={printerId}
      unit={unit}
      message={message}
      onAssigned={refresh}
      reread={again}
    >
      {content}
    </SlotWithDetails>
  );
}

/**
 * A count that goes up when the slot's spool should be read again: on `refresh`, and every so
 * often, as another tab or device may put a spool there.
 */
function useReread(): [number, () => void] {
  const [again, setAgain] = useState(0);
  const refresh = useCallback(() => setAgain((n) => n + 1), []);
  useEffect(() => {
    const timer = setInterval(refresh, REREAD_MS);
    return () => clearInterval(timer);
  }, [refresh]);
  return [again, refresh];
}

/** The slot as the card shows it: loaded with the spool put in its place, by its material and color. */
function heldAs(slot: Slot, answer: SlotAnswer): Slot {
  if (answer.spool.state !== "found") return slot;
  const { material, hex } = answer.spool.spool;
  return { ...slot, loaded: true, material: material ?? null, color: hex ?? null };
}
