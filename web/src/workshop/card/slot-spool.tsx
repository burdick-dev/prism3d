import type { Slot } from "../data/printers";
import { addFromSlotHref, type SlotPlace, type SlotSpool, type SlotUnit, type TaggedSpool } from "../data/slot-spool";
import { AssignSpool } from "./assign-spool";

/**
 * The spool in a slot (Figma 222:1219): one of your spools, found by the slot's RFID tag or, for a
 * slot with none, put in its place; a tag no spool has, which can be added as a spool; or no tag
 * and no spool, where you choose which of your spools is there.
 */
export function SlotSpoolBox({
  slot,
  printerId,
  unit,
  answer,
  place,
  assigned,
}: {
  slot: Slot;
  printerId: string;
  unit: SlotUnit;
  answer: SlotSpool;
  place: SlotPlace | null;
  assigned: (spool: TaggedSpool) => void;
}) {
  if (answer.state === "reading") {
    return (
      <p className="spool" aria-live="polite">
        Looking for its spool…
      </p>
    );
  }
  if (answer.state === "unread") return <p className="spool">Your spools can't be read right now.</p>;
  if (answer.state === "found") {
    const { spool } = answer;
    const name = spool.color_name ?? slot.material ?? "Spool";
    return (
      <div className="spool">
        <p>
          <span className="spool-color">{name}</span>
          <span className="spool-code"> · {spool.code}</span> · {Math.round(spool.remaining_weight_grams)} g left
        </p>
        <a href={`/filament/spools/${spool.code}`}>Open spool →</a>
      </div>
    );
  }
  if (!slot.tag) {
    if (!place) return <p className="spool">No RFID tag, so this slot can't be matched to a spool yet.</p>;
    return <AssignSpool slot={slot} place={place} href={addFromSlotHref(slot, printerId, unit)} assigned={assigned} />;
  }
  return (
    <div className="spool">
      <p>Not in your spools yet. No spool has this slot's RFID tag.</p>
      <a href={addFromSlotHref(slot, printerId, unit)}>Add this spool →</a>
    </div>
  );
}
