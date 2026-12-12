import type { Slot } from "../data/printers";
import { addFromSlotHref, useSlotSpool } from "../data/slot-spool";

/**
 * The spool in a slot (Figma 222:1219): one of your spools, found by the slot's RFID tag; a tag
 * no spool has, which can be added as a spool; or no tag, which can't be matched yet.
 */
export function SlotSpoolBox({ slot, printerId, unit }: { slot: Slot; printerId: string; unit?: string }) {
  if (!slot.tag) return <p className="spool">No RFID tag, so this slot can't be matched to a spool yet.</p>;
  return <TaggedSpool slot={slot} printerId={printerId} unit={unit} />;
}

function TaggedSpool({ slot, printerId, unit }: { slot: Slot; printerId: string; unit?: string }) {
  const answer = useSlotSpool(slot.tag);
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
          #{spool.number} {name} · {Math.round(spool.remaining_weight_grams)} g left
        </p>
        <a href={`/filament/spools/${spool.number}`}>Open spool →</a>
      </div>
    );
  }
  return (
    <div className="spool">
      <p>Not in your spools yet. No spool has this slot's RFID tag.</p>
      <a href={addFromSlotHref(slot, printerId, unit)}>Add this spool →</a>
    </div>
  );
}
