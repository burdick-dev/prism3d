import "./detail.css";
import { type Details, facts } from "../data/details";

/**
 * Signal, door, and notices, as chips: "Wi-Fi −48 dBm", "Door closed", and notices in red while
 * there are any. A door open during a job gets the paused dot (Figma, Door opens during a print).
 * A compact card shows the values alone. Nothing when the printer reports none.
 */
export function CardFacts({ details, doorRaised }: { details: Details; doorRaised?: boolean }) {
  const list = facts(details, doorRaised);
  if (list.length === 0) return null;
  return (
    <ul className="facts" aria-label="Printer facts">
      {list.map((fact) => (
        <li key={fact.kind} aria-label={fact.label} className={fact.alert ? "alert" : fact.warn ? "warn" : undefined}>
          <span className="long" aria-hidden="true">
            {fact.name ? <span className="fact-name">{fact.name}</span> : null}
            {fact.value}
          </span>
          <span className="short" aria-hidden="true">
            {fact.short}
          </span>
        </li>
      ))}
    </ul>
  );
}
