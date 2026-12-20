import { useState } from "react";
import { Banner } from "../../ui";
import { getUnlinkedSlots, slotName, type UnlinkedSlot } from "../data/rfid-tags";
import { useLoad } from "../data/use-catalog";
import { SpoolDialog } from "./dialog";
import "./spool-changes.css";
import "./rfid-choices.css";

/**
 * Link an RFID tag (Figma 267:2762, phone sheet 271:2702): the slots whose tag none of your spools
 * has, each with Link. Opened from a spool's Link from slot… and from Add a spool's Use a tag from
 * an AMS…. `onLink` answers the words to show when the link is refused, or `null`.
 */
export function LinkRfidTag({
  onLink,
  onClose,
}: {
  onLink: (slot: UnlinkedSlot) => Promise<string | null>;
  onClose: () => void;
}) {
  const { value: slots, error: unread } = useLoad<UnlinkedSlot[]>("unlinked slots", getUnlinkedSlots);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const link = async (slot: UnlinkedSlot) => {
    setBusy(true);
    const refused = await onLink(slot);
    setBusy(false);
    setError(refused);
  };
  // A link in progress finishes before the dialog closes, so its answer cannot close another.
  const close = () => {
    if (!busy) onClose();
  };
  return (
    <SpoolDialog
      title="Link an RFID tag"
      detail="Choose the slot this spool is in. Linking the tag also places the spool there."
      className="rfid-dialog"
      onClose={close}
    >
      {!slots && !unread ? (
        <p className="quiet" aria-live="polite">
          Loading…
        </p>
      ) : null}
      {slots?.length ? (
        <ul className="rfid-choices">
          {slots.map((slot) => {
            const name = slotName(slot.place, slot.position);
            return (
              <li key={`${slot.kind} ${slot.value}`}>
                <span>
                  <strong>{name}</strong>
                  <small>{[slot.filament, slot.brand].filter(Boolean).join(" · ")}</small>
                  {slot.placed ? <small>Placing a different spool moves {slot.placed} to Holding.</small> : null}
                </span>
                <button
                  type="button"
                  className="text-link"
                  disabled={busy}
                  aria-label={`Link ${name}`}
                  onClick={() => void link(slot)}
                >
                  Link
                </button>
              </li>
            );
          })}
        </ul>
      ) : null}
      {slots ? (
        <p className="rfid-note">
          Not listed? Load the spool in an AMS so the printer can read its tag. A tag already on another spool is not
          listed; remove it from that spool first.
        </p>
      ) : null}
      {unread ? <Banner>The printers' slots could not be read. Reload the page to try again.</Banner> : null}
      {error ? <Banner>{error}</Banner> : null}
      <div className="spool-actions">
        <button type="button" className="pill secondary" disabled={busy} onClick={close}>
          Cancel
        </button>
      </div>
    </SpoolDialog>
  );
}
