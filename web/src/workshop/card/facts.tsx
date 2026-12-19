import "./detail.css";
import { useCallback, useState } from "react";
import { type Details, facts, type NoticesFact, type PassiveFact } from "../data/details";
import type { PrinterError } from "../data/errors";
import { Panel } from "./panel";
import { PlaceMessage } from "./place-message";
import { PrinterGlyph } from "./printer-glyph";

/**
 * Signal and door are passive facts. The door warning spells out "Door open" at every width.
 * Notices show a count and open the printer's messages. Nothing when the printer reports none.
 */
export function CardFacts({
  details,
  doorRaised,
  notices = [],
  warningsOnly = false,
}: {
  details: Details;
  doorRaised?: boolean;
  notices?: PrinterError[];
  warningsOnly?: boolean;
}) {
  const allFacts = facts(details, doorRaised, notices.length);
  const list = warningsOnly ? allFacts.filter(isWarning) : allFacts;
  if (list.length === 0) return null;
  return (
    <ul className="facts" aria-label="Printer facts">
      {list.map((fact) =>
        fact.kind === "notices" ? (
          <NoticesChip key={fact.kind} fact={fact} notices={notices} />
        ) : (
          <PassiveFactChip key={fact.kind} fact={fact} />
        ),
      )}
    </ul>
  );
}

function isWarning(fact: PassiveFact | NoticesFact) {
  return fact.kind === "notices" || (fact.kind === "door" && fact.open);
}

function PassiveFactChip({ fact }: { fact: PassiveFact }) {
  const glyph = fact.kind === "wifi" ? "wifi" : fact.open ? "doorOpen" : "doorClosed";
  return (
    <li aria-label={fact.label} className={fact.warn ? "warn" : undefined}>
      <PrinterGlyph name={glyph} />
      <span aria-hidden="true">{fact.text}</span>
    </li>
  );
}

/** The notices chip, which opens the printer's messages, most serious first. */
function NoticesChip({ fact, notices }: { fact: NoticesFact; notices: PrinterError[] }) {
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
        <span className="long" aria-hidden="true">
          {fact.text}
        </span>
        <span className="short" aria-hidden="true">
          {fact.short}
        </span>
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
