import { useId, useRef } from "react";
import { Select } from "../ui";
import type { FleetResults, FleetView, GroupBy, PrintOrder, StatusFilter } from "./data/fleet";
import { fleetCounts, type Printer } from "./data/printers";

export type ChangeFleet = (change: Partial<FleetView>) => void;

const statuses: { status: StatusFilter; label: string; short?: string }[] = [
  { status: "all", label: "All printers" },
  { status: "attention", label: "Needs attention", short: "Attention" },
  { status: "printing", label: "Printing" },
  { status: "idle", label: "Idle" },
  { status: "offline", label: "Offline" },
];

export function FleetStatusFilters({
  printers,
  selected,
  searching,
  onChange,
}: {
  printers: readonly Printer[];
  selected: StatusFilter;
  searching: boolean;
  onChange: ChangeFleet;
}) {
  const counts = { all: printers.length, ...fleetCounts(printers) };
  return (
    <section className="counts" aria-label="Fleet">
      {statuses.map(({ status, label, short }) => (
        <button
          key={status}
          className={`count ${status}`}
          type="button"
          aria-label={`${label}: ${counts[status]}`}
          aria-pressed={!searching && selected === status}
          disabled={searching}
          onClick={() => onChange({ status })}
        >
          <span>
            {status !== "all" ? <i aria-hidden="true" /> : null}
            <span className="long">{label}</span>
            <span className="short">{short ?? label}</span>
          </span>
          <strong>{counts[status]}</strong>
        </button>
      ))}
    </section>
  );
}

export function FleetControls({
  view,
  results,
  onChange,
}: {
  view: FleetView;
  results: FleetResults;
  onChange: ChangeFleet;
}) {
  const search = useRef<HTMLInputElement>(null);
  const help = useId();
  return (
    <>
      <div className="fleet-search">
        <input
          ref={search}
          value={view.query}
          onChange={(event) => onChange({ query: event.currentTarget.value })}
          placeholder="Find a printer"
          aria-label="Find a printer"
          aria-describedby={help}
        />
        {view.query !== "" ? (
          <button
            type="button"
            className="fleet-clear"
            onClick={() => {
              onChange({ query: "" });
              search.current?.focus();
            }}
          >
            Clear search
          </button>
        ) : null}
        <p id={help} className="hint">
          {results.searching
            ? "Searching all printers, including offline. View filters resume when you clear search."
            : "Searches all printers, including offline."}
        </p>
      </div>
      {!results.searching ? <FleetGroupControls view={view} results={results} onChange={onChange} /> : null}
    </>
  );
}

function FleetGroupControls({
  view,
  results,
  onChange,
}: {
  view: FleetView;
  results: FleetResults;
  onChange: ChangeFleet;
}) {
  return (
    <div className="fleet-controls">
      <Select
        label="Group by"
        value={view.groupBy}
        onChange={(event) => onChange({ groupBy: event.currentTarget.value as GroupBy, only: null })}
      >
        <option value="none">None</option>
        <option value="model">Printer model</option>
        <option value="brand">Brand</option>
        <option value="location">Location</option>
      </Select>
      {view.groupBy !== "none" ? (
        <Select
          label="Only show"
          value={results.only?.key ?? ""}
          onChange={(event) => {
            const key = event.currentTarget.value;
            const group = results.choices.find((choice) => choice.key === key);
            onChange({ only: group ? { key, label: group.label } : null });
          }}
        >
          <option value="">All groups</option>
          {results.missingOnly ? (
            <option value={results.missingOnly.key}>{results.missingOnly.label} (no printers)</option>
          ) : null}
          {results.choices.map(({ key, label }) => (
            <option key={key} value={key}>
              {label}
            </option>
          ))}
        </Select>
      ) : null}
      {view.status === "all" ? (
        <label className="toggle">
          <input
            type="checkbox"
            checked={view.hideOffline}
            onChange={(event) => onChange({ hideOffline: event.currentTarget.checked })}
          />
          Hide offline
        </label>
      ) : null}
    </div>
  );
}

export function PrintingSort({ order, onChange }: { order: PrintOrder; onChange: ChangeFleet }) {
  return (
    <Select
      label="Sort printing jobs"
      value={order}
      onChange={(event) => onChange({ printOrder: event.currentTarget.value as PrintOrder })}
    >
      <optgroup label="Remaining print time">
        <option value="soonest">Finishing soonest</option>
        <option value="latest">Finishing latest</option>
      </optgroup>
      <optgroup label="Estimated total print length">
        <option value="shortest">Shortest estimated total</option>
        <option value="longest">Longest estimated total</option>
      </optgroup>
    </Select>
  );
}
