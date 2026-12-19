import { materialName } from "../../material";
import type { Slot } from "../data/printers";
import { addFromSlotHref, type SlotPlace, type SlotSpool, type SlotUnit, type TaggedSpool } from "../data/slot-spool";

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
  onAssign,
}: {
  slot: Slot;
  printerId: string;
  unit: SlotUnit;
  answer: SlotSpool;
  place: SlotPlace | null;
  /** Opens the dialog that chooses a spool for a slot with no tag. */
  onAssign?: (place: SlotPlace) => void;
}) {
  if (answer.state === "reading") {
    return (
      <p className="spool" aria-live="polite">
        Looking for its spool…
      </p>
    );
  }
  if (answer.state === "unread") return <p className="spool">Your spools can't be read right now.</p>;
  if (answer.state === "found") return <Found slot={slot} spool={answer.spool} place={place} onAssign={onAssign} />;
  if (slot.tag) {
    return (
      <div className="spool">
        <p>Not in your spools yet. No spool has this slot's RFID tag.</p>
        {onAssign ? <a href={addFromSlotHref(slot, printerId, unit)}>Add this spool →</a> : null}
      </div>
    );
  }
  return (
    <div className="spool">
      <p>
        {slot.loaded ? "No RFID tag, so this slot can't be matched to a spool yet." : "No spool is assigned to it."}
      </p>
      {place && onAssign ? <AssignButton place={place} onAssign={onAssign} label="Assign a spool…" /> : null}
      {onAssign ? <a href={addFromSlotHref(slot, printerId, unit)}>Add a spool →</a> : null}
    </div>
  );
}

/** One of your spools: found by the slot's tag, or put in its place, which can be changed. */
function Found({
  slot,
  spool,
  place,
  onAssign,
}: {
  slot: Slot;
  spool: TaggedSpool;
  place: SlotPlace | null;
  onAssign?: (place: SlotPlace) => void;
}) {
  return (
    <div className="spool">
      <p>
        <span className="spool-color">
          {spool.color_name ?? (slot.material ? materialName(slot.material) : "Spool")}
        </span>
        <span className="spool-code"> · {spool.code}</span> · {Math.round(spool.remaining_weight_grams)} g left
      </p>
      <a href={`/filament/spools/${spool.code}`}>Open spool →</a>
      {!slot.tag && place && onAssign ? (
        <AssignButton place={place} onAssign={onAssign} label="Assign a different spool" />
      ) : null}
    </div>
  );
}

function AssignButton({
  place,
  label,
  onAssign,
}: {
  place: SlotPlace;
  label: string;
  onAssign: (place: SlotPlace) => void;
}) {
  return (
    <button type="button" className="assign-open" onClick={() => onAssign(place)}>
      {label}
    </button>
  );
}
