import { useState } from "react";
import type { Slot } from "../data/printers";
import { assignSpool, useCandidates } from "../data/slot-assign";
import type { SlotPlace, TaggedSpool } from "../data/slot-spool";

/**
 * A slot whose filament has no RFID tag can't be found by it, so you choose which of your spools
 * is there: one that is not in a printer, those of the slot's material first. It goes in the slot's
 * place, which Places shows too.
 */
export function AssignSpool({
  slot,
  place,
  href,
  assigned,
}: {
  slot: Slot;
  place: SlotPlace;
  href: string;
  assigned: (spool: TaggedSpool) => void;
}) {
  const { found: candidates, retry } = useCandidates(slot.material);
  const [code, setCode] = useState("");
  const [refusal, setRefusal] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const choose = Array.isArray(candidates) ? candidates.find((candidate) => candidate.code === code) : undefined;
  const assign = async () => {
    if (!choose) return;
    setBusy(true);
    const refused = await assignSpool(choose.code, place);
    setBusy(false);
    setRefusal(refused);
    if (!refused) {
      assigned({ code: choose.code, color_name: choose.name, remaining_weight_grams: choose.grams });
    }
  };
  if (candidates === "unread") {
    return (
      <div className="spool">
        <p>Your spools can't be read right now.</p>
        <button type="button" onClick={retry}>
          Try again
        </button>
      </div>
    );
  }
  if (candidates === null) {
    return (
      <p className="spool" aria-live="polite">
        No RFID tag. Looking for your spools…
      </p>
    );
  }
  if (candidates.length === 0) {
    return (
      <div className="spool">
        <p>No RFID tag, and none of your spools is free to put here.</p>
        <a href={href}>Add a spool →</a>
      </div>
    );
  }
  return (
    <div className="spool assign">
      <p>No RFID tag, so choose which of your spools is here.</p>
      <select aria-label="Spool in this slot" value={code} onChange={(event) => setCode(event.target.value)}>
        <option value="" disabled>
          Choose a spool
        </option>
        {candidates.map((candidate) => (
          <option key={candidate.code} value={candidate.code}>
            {candidate.name} · {candidate.code} · {candidate.grams} g
          </option>
        ))}
      </select>
      <button type="button" disabled={!choose || busy} onClick={assign}>
        Assign
      </button>
      {refusal ? <p role="alert">{refusal}</p> : null}
    </div>
  );
}
