import { useAccess } from "../../access";
import { materialName } from "../../material";
import type { Slot } from "../data/printers";
import { addFromSlotHref, type SlotPlace, type SlotSpool, type SlotUnit, type TaggedSpool } from "../data/slot-spool";

type OpenAssignment = (place: SlotPlace) => void;
type SlotEdits = { assign?: (() => void) | undefined; addHref?: string };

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
  onAssign?: OpenAssignment | undefined;
}) {
  const edits = slotEdits(slot, printerId, unit, place, useAccess().role === "guest" ? undefined : onAssign);
  switch (answer.state) {
    case "reading":
      return (
        <p className="spool" aria-live="polite">
          Looking for its spool…
        </p>
      );
    case "unread":
      return <p className="spool">Your spools can't be read right now.</p>;
    case "found":
      return <Found material={slot.material} spool={answer.spool} assign={edits.assign} />;
    case "none":
      return <Unmatched slot={slot} {...edits} />;
  }
}

/** Monitoring allows neither edit. In a writable card, only assignment needs an untagged place. */
function slotEdits(
  slot: Slot,
  printerId: string,
  unit: SlotUnit,
  place: SlotPlace | null,
  onAssign?: OpenAssignment,
): SlotEdits {
  if (!onAssign) return {};
  return {
    addHref: addFromSlotHref(slot, printerId, unit),
    assign: slot.tag || !place ? undefined : () => onAssign(place),
  };
}

function Unmatched({ slot, assign, addHref }: { slot: Slot } & SlotEdits) {
  const { message, addLabel } = unmatchedCopy(slot);
  return (
    <div className="spool">
      <p>{message}</p>
      <AssignButton onAssign={assign} label="Assign a spool…" />
      {addHref ? <a href={addHref}>{addLabel}</a> : null}
    </div>
  );
}

function unmatchedCopy({ tag, loaded }: Slot) {
  if (tag) {
    return { message: "Not in your spools yet. No spool has this slot's RFID tag.", addLabel: "Add this spool →" };
  }
  return {
    message: loaded ? "No RFID tag, so this slot can't be matched to a spool yet." : "No spool is assigned to it.",
    addLabel: "Add a spool →",
  };
}

/** One of your spools: found by the slot's tag, or put in its place, which can be changed. */
function Found({
  material,
  spool,
  assign,
}: {
  material: Slot["material"];
  spool: TaggedSpool;
  assign?: (() => void) | undefined;
}) {
  return (
    <div className="spool">
      <p>
        <span className="spool-color">{spool.color_name ?? (material ? materialName(material) : "Spool")}</span>
        <span className="spool-code"> · {spool.code}</span> · {Math.round(spool.remaining_weight_grams)} g left
      </p>
      <a href={`/filament/spools/${spool.code}`}>Open spool →</a>
      <AssignButton onAssign={assign} label="Assign a different spool" />
    </div>
  );
}

function AssignButton({ label, onAssign }: { label: string; onAssign?: (() => void) | undefined }) {
  if (!onAssign) return null;
  return (
    <button type="button" className="assign-open" onClick={onAssign}>
      {label}
    </button>
  );
}
