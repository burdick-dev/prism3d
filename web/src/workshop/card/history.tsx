import "./history.css";
import { type ReactNode, useState } from "react";
import { RANGES, type Range, useHistory } from "../data/history";
import { HistoryChart } from "./history-chart";

/**
 * A panel's History (Figma, History ranges): the range switch, the graph, its legend when there is
 * a target, and Now, Avg, Min and Max. "This print" is offered only while a job is current, and is
 * chosen when the panel opens then; otherwise 24 h is.
 */
export function PanelHistory({
  printerId,
  series,
  name,
  unit,
}: {
  printerId: string;
  series: string;
  /** What the solid line is, for the legend and the table: "Bed", "Nozzle", "Part fan". */
  name: string;
  unit: "°" | "%";
}) {
  const [range, setRange] = useState<Range>("print");
  const history = useHistory(printerId, series, range);
  const job = history?.job_started != null;
  // This print is chosen only as the panel opens during a job: once an answer shows none, 24 h
  // stays chosen, so a job that starts later does not change the graph unasked.
  if (history && !job && range === "print") setRange("24h");
  const shown: Range = job || range !== "print" ? range : "24h";
  const targets = !!history?.points.some((point) => point.target != null);
  return (
    <section className="history" aria-label="History">
      <div className="history-head">
        <h5>History</h5>
        <fieldset className="history-range">
          <legend className="visually-hidden">Range</legend>
          {job ? (
            <button type="button" aria-pressed={shown === "print"} onClick={() => setRange("print")}>
              This print
            </button>
          ) : null}
          {RANGES.map((option) => (
            <button
              key={option.range}
              type="button"
              aria-pressed={shown === option.range}
              onClick={() => setRange(option.range)}
            >
              {option.label}
            </button>
          ))}
        </fieldset>
      </div>
      {history ? <HistoryChart history={history} unit={unit} name={name} /> : <div className="history-chart" />}
      {targets ? (
        <ul className="history-legend" aria-hidden="true">
          <li>
            <i className="dashed" />
            Target
          </li>
          <li>
            <i />
            {name}
          </li>
        </ul>
      ) : null}
      {history?.stats ? (
        <dl className="history-stats">
          <Stat name="Now" value={whole(history.stats.now, unit)} />
          <Stat name="Avg" value={whole(history.stats.avg, unit)} />
          <Stat name="Min" value={whole(history.stats.min, unit)} />
          <Stat name="Max" value={whole(history.stats.max, unit)} />
        </dl>
      ) : null}
    </section>
  );
}

function Stat({ name, value }: { name: string; value: string }) {
  return (
    <div>
      <dt>{name}</dt>
      <dd>{value}</dd>
    </div>
  );
}

/**
 * "Details and Set temperature", or "Details" on a fan: the rest of the panel, folded under the
 * graph until opened.
 */
export function PanelMore({ title, children }: { title: string; children: ReactNode }) {
  return (
    <details className="panel-more">
      <summary>
        {title}
        <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
          <path d="M4 6l4 4 4-4" />
        </svg>
      </summary>
      <div className="panel-more-body">{children}</div>
    </details>
  );
}

/** "62°" or "80%": a stat is whole, as the tiles have no room for tenths. */
function whole(value: number, unit: "°" | "%") {
  return `${Math.round(value)}${unit}`;
}
