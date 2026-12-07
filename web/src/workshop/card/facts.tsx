import "./detail.css";
import { type Details, type Fact, facts } from "../data/details";

const icons: Record<Fact["kind"], string> = {
  wifi: "M2 6.2a8.5 8.5 0 0 1 12 0M4.2 8.6a5.4 5.4 0 0 1 7.6 0M6.4 11a2.3 2.3 0 0 1 3.2 0M8 13v.1",
  door: "M3.5 14V2.5h7V14M2 14h12M8.5 8.2v.1",
  notices: "M8 2 14.5 13.5h-13L8 2ZM8 6.5v3M8 11.5v.1",
};

/** Signal, door, and notices, as muted chips. Nothing when the printer reports none of them. */
export function CardFacts({ details }: { details: Details }) {
  const list = facts(details);
  if (list.length === 0) return null;
  return (
    <ul className="facts" aria-label="Printer facts">
      {list.map((fact) => (
        <li key={fact.kind} aria-label={fact.label}>
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path d={icons[fact.kind]} />
          </svg>
          {fact.text}
        </li>
      ))}
    </ul>
  );
}
