import type { PrinterError } from "../data/errors";
import { type Slot, slotLabel } from "../data/printers";
import { CautionMark } from "./place-message";

/** One slot's tile: its number, color, material or "Empty", and what is left. */
export function SlotContent({ slot, message }: { slot: Slot; message: PrinterError | null }) {
  return (
    <>
      <span>
        {slot.color ? <i style={{ background: slot.color }} aria-hidden="true" /> : null}
        {slot.external ? `Ext ${slot.index}` : slot.index}
        {message ? <CautionMark error={message} /> : null}
      </span>
      <strong title={slotLabel(slot)}>{slotLabel(slot)}</strong>
      {slot.remaining != null ? <Remaining percent={slot.remaining} color={slot.color} /> : null}
    </>
  );
}

/** How much is left, as a bar in the filament's own color and a percentage. */
function Remaining({ percent, color }: { percent: number; color: string | null }) {
  const rounded = Math.round(percent);
  return (
    <small className="remaining">
      <b aria-hidden="true">
        <b style={{ width: `${rounded}%`, background: color ?? undefined }} />
      </b>
      {rounded}%<span className="visually-hidden"> left</span>
    </small>
  );
}
