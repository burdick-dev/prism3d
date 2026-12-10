import "./detail.css";
import { useCallback, useState } from "react";
import { type Details, type Fact, facts } from "../data/details";
import type { PrinterError } from "../data/errors";
import { Panel } from "./panel";
import { PlaceMessage } from "./place-message";

/**
 * Signal, door, and notices, as chips: "Wi-Fi −48 dBm", "Door closed", and "2 notices" in red
 * while the printer has messages about itself as a whole. Pressing notices lists them (Figma,
 * Printer messages: Notices list). A door open during a job gets the paused dot (Figma, Door opens
 * during a print). A compact card shows the values alone. Nothing when the printer reports none.
 */
export function CardFacts({
  details,
  doorRaised,
  notices = [],
}: {
  details: Details;
  doorRaised?: boolean;
  notices?: PrinterError[];
}) {
  const list = facts(details, doorRaised, notices.length);
  if (list.length === 0) return null;
  return (
    <ul className="facts" aria-label="Printer facts">
      {list.map((fact) =>
        fact.kind === "notices" ? (
          <NoticesChip key={fact.kind} fact={fact} notices={notices} />
        ) : (
          <li key={fact.kind} aria-label={fact.label} className={fact.warn ? "warn" : undefined}>
            <FactText fact={fact} />
          </li>
        ),
      )}
    </ul>
  );
}

function FactText({ fact }: { fact: Fact }) {
  return (
    <>
      <span className="long" aria-hidden="true">
        {fact.name ? <span className="fact-name">{fact.name}</span> : null}
        {fact.value}
      </span>
      <span className="short" aria-hidden="true">
        {fact.short}
      </span>
    </>
  );
}

/** The notices chip, which opens the printer's messages, most serious first. */
function NoticesChip({ fact, notices }: { fact: Fact; notices: PrinterError[] }) {
  const [open, setOpen] = useState(false);
  const close = useCallback(() => setOpen(false), []);
  return (
    <li className="alert notices">
      <button
        type="button"
        aria-label={fact.label}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <FactText fact={fact} />
      </button>
      {open ? (
        <Panel title="Notices" onClose={close}>
          {() => (
            <div className="notices-list">
              {notices.map((notice) => (
                <PlaceMessage key={`${notice.message} ${notice.code ?? notice.said ?? ""}`} error={notice} />
              ))}
            </div>
          )}
        </Panel>
      ) : null}
    </li>
  );
}
