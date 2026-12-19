import "./details-disclosure.css";

export type PrinterDisclosure = { expanded: boolean; onToggle: () => void };

export function DetailsDisclosure({
  name,
  panel,
  expanded,
  onToggle,
}: PrinterDisclosure & { name: string; panel: string }) {
  return (
    <button
      type="button"
      className="card-details-toggle"
      aria-label={`${expanded ? "Hide" : "Show"} details, ${name}`}
      aria-controls={panel}
      aria-expanded={expanded}
      onClick={onToggle}
    >
      <span>
        <svg viewBox="0 0 16 16" aria-hidden="true" focusable="false">
          <path d="m3 6 5 5 5-5" />
        </svg>
      </span>
    </button>
  );
}
