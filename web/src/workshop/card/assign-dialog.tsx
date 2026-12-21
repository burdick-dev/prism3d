import { materialName } from "../../material";
import "./assign-dialog.css";
import { useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { searched } from "../../spool-search";
import { Button } from "../../ui";
import { filamentTitle } from "../data/filament";
import type { Slot } from "../data/printers";
import { type Candidate, useCandidates } from "../data/slot-assign";
import { matches } from "../data/slot-match";
import type { SlotPlace } from "../data/slot-spool";
import { useAssign } from "../data/use-assign";

/** What the slot reports, as the filter names it: "PLA in this color", "this color", or "this filament". */
function reportedWords(slot: Slot): string {
  const material = slot.material ? materialName(slot.material) : null;
  if (material && slot.color) return `${material} in a close color`;
  return material ?? (slot.color ? "a close color" : "this slot");
}

/**
 * Choose which of your spools is in a slot whose filament has no RFID tag. It starts with the
 * spools that match what the slot reports, the material and a close color, and a search and one
 * switch reach the rest. A native modal dialog: Escape or a press outside closes it.
 */
export function AssignDialog({
  slot,
  place,
  title,
  onAssigned,
  onClose,
}: {
  slot: Slot;
  place: SlotPlace;
  title: string;
  onAssigned: () => void;
  onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  useEffect(() => {
    const node = dialog.current;
    if (node && !node.open) node.showModal();
    return () => {
      if (node?.open) node.close();
    };
  }, []);
  return createPortal(
    <dialog
      ref={dialog}
      aria-labelledby={titleId}
      className="assign-dialog"
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      // A press, not a click: a drag that starts in the dialog and ends on the backdrop is not a dismissal.
      onMouseDown={(event) => event.target === event.currentTarget && onClose()}
    >
      <div className="assign-body">
        <h2 id={titleId}>{title}</h2>
        <Choosing slot={slot} place={place} onAssigned={onAssigned} onClose={onClose} />
      </div>
    </dialog>,
    document.body,
  );
}

function Choosing({
  slot,
  place,
  onAssigned,
  onClose,
}: {
  slot: Slot;
  place: SlotPlace;
  onAssigned: () => void;
  onClose: () => void;
}) {
  const { found, retry } = useCandidates({ material: slot.material, color: slot.color });
  const [query, setQuery] = useState("");
  const [only, setOnly] = useState(true);
  const [code, setCode] = useState("");
  const { busy, refusal, assign } = useAssign(place, { assigned: onAssigned, close: onClose });
  const spools = Array.isArray(found) ? found : [];
  const shown = spools.filter((spool) => (!only || matches(spool)) && searched(query, spool.name, spool.code));
  // Only a spool the list shows can be assigned: a search or the switch may have hidden the one chosen.
  const chosen = shown.find((spool) => spool.code === code);
  return (
    <>
      <Reported slot={slot} />
      <Filters slot={slot} query={query} setQuery={setQuery} only={only} setOnly={setOnly} />
      <Spools found={found} shown={shown} code={code} choose={setCode} retry={retry} only={only} />
      {refusal ? <p role="alert">{refusal}</p> : null}
      <div className="actions">
        <Button type="button" variant="secondary" onClick={() => onClose()}>
          Cancel
        </Button>
        <AssignButton chosen={chosen} busy={busy} assign={assign} />
      </div>
    </>
  );
}

/** What the slot reports, so the spools can be told from it. */
function Reported({ slot }: { slot: Slot }) {
  if (slot.unreported) {
    return (
      <p className="assign-reported">
        {slot.loaded ? "From your inventory: " : null}
        {filamentTitle(slot)}.
      </p>
    );
  }
  return (
    <p className="assign-reported">
      {slot.color ? <i style={{ background: slot.color }} aria-hidden="true" /> : null}
      The slot reports{" "}
      {[slot.material ? materialName(slot.material) : null, slot.color].filter(Boolean).join(" · ") || "no filament"}.
    </p>
  );
}

function AssignButton({
  chosen,
  busy,
  assign,
}: {
  chosen: Candidate | undefined;
  busy: boolean;
  assign: (code: string) => void;
}) {
  return (
    <Button type="button" disabled={!chosen || busy} onClick={() => chosen && assign(chosen.code)}>
      {busy ? "Assigning…" : "Assign"}
    </Button>
  );
}

function Filters({
  slot,
  query,
  setQuery,
  only,
  setOnly,
}: {
  slot: Slot;
  query: string;
  setQuery: (query: string) => void;
  only: boolean;
  setOnly: (only: boolean) => void;
}) {
  return (
    <>
      <input
        type="search"
        aria-label="Search your spools"
        placeholder="Search by name, color or code"
        value={query}
        onChange={(event) => setQuery(event.target.value)}
      />
      <label className="assign-only">
        <input type="checkbox" checked={only} onChange={(event) => setOnly(event.target.checked)} />
        Only {reportedWords(slot)}
      </label>
    </>
  );
}

function Spools({
  found,
  shown,
  code,
  choose,
  retry,
  only,
}: {
  found: Candidate[] | "unread" | null;
  shown: Candidate[];
  code: string;
  choose: (code: string) => void;
  retry: () => void;
  only: boolean;
}) {
  if (found === "unread") {
    return (
      <p className="assign-note">
        Your spools can't be read right now.{" "}
        <button type="button" className="text-link" onClick={retry}>
          Try again
        </button>
      </p>
    );
  }
  if (found === null) {
    return (
      <p className="assign-note" aria-live="polite">
        Looking for your spools…
      </p>
    );
  }
  if (shown.length === 0) {
    return (
      <p className="assign-note">
        {only ? "None of your spools match. Switch off the filter above to see them all." : "None of your spools fit."}
      </p>
    );
  }
  return (
    <fieldset className="assign-list">
      <legend className="visually-hidden">Your spools</legend>
      {shown.map((spool) => (
        <label key={spool.code} className="assign-row">
          <input
            type="radio"
            name="spool"
            value={spool.code}
            checked={code === spool.code}
            onChange={() => choose(spool.code)}
          />
          <i style={{ background: spool.hex ?? "transparent" }} aria-hidden="true" />
          <span>
            <strong>{spool.name}</strong>
            <small>
              {spool.code} · {spool.grams} g
            </small>
          </span>
        </label>
      ))}
    </fieldset>
  );
}
