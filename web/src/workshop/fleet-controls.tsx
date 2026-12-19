import { useId, useRef } from "react";
import { Select } from "../ui";
import {
  type FleetResults,
  type FleetView,
  type GroupBy,
  type PrintOrder,
  printerCount,
  type StatusFilter,
} from "./data/fleet";
import { fleetCounts, type Printer } from "./data/printers";
import type { FleetDisplay } from "./data/use-fleet-display";
import { FleetLayoutSwitch } from "./fleet-layout-switch";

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

export function FleetToolbar({
  hasPrinters,
  results,
  view,
  display,
  camerasHidden = 0,
  onChange,
}: {
  hasPrinters: boolean;
  results: FleetResults;
  view: FleetView;
  display: Pick<FleetDisplay, "layout" | "setLayout">;
  camerasHidden?: number;
  onChange: ChangeFleet;
}) {
  const emptySearch = results.searching && results.shown.length === 0 && !camerasHidden;
  const count = camerasHidden
    ? `${results.shown.length} of ${printerCount(results.shown.length + camerasHidden)} · ${camerasHidden} without a camera hidden`
    : `${printerCount(results.shown.length)}${results.searching ? " found" : ""}`;
  return (
    <div className="fleet-overview">
      <div className="fleet-toolbar">
        <FleetSearch query={view.query} searching={results.searching} onChange={onChange} />
        <div className="fleet-result-line">
          {hasPrinters ? (
            <div className={emptySearch ? "fleet-results empty" : "fleet-results"}>
              <h2 aria-live="polite">{emptySearch ? "No matching printers" : count}</h2>
              {emptySearch ? <p>Try another printer name or model.</p> : null}
            </div>
          ) : null}
          <FleetLayoutSwitch {...display} />
        </div>
        {hasPrinters ? <FleetResultControls view={view} results={results} onChange={onChange} /> : null}
      </div>
    </div>
  );
}

function FleetSearch({ query, searching, onChange }: { query: string; searching: boolean; onChange: ChangeFleet }) {
  const search = useRef<HTMLInputElement>(null);
  const field = useId();
  const help = useId();
  return (
    <div className="fleet-search">
      <label htmlFor={field}>Find a printer</label>
      <div className="fleet-search-field">
        <input
          id={field}
          ref={search}
          value={query}
          onChange={(event) => onChange({ query: event.currentTarget.value })}
          placeholder="Find a printer"
          aria-label="Find a printer"
          aria-describedby={help}
        />
        {query !== "" ? (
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
      </div>
      <p id={help} className="hint">
        {searching
          ? "Searches the whole fleet. Clear to restore filters."
          : "Search by name or model, including offline."}
      </p>
    </div>
  );
}

function FleetResultControls({
  view,
  results,
  onChange,
}: {
  view: FleetView;
  results: FleetResults;
  onChange: ChangeFleet;
}) {
  if (results.searching) return null;
  const canGroup = results.shown.length > 1;
  const singleScope = results.shown.length === 1 ? results.only : null;
  const printing = view.status === "printing";
  const all = view.status === "all";
  if (!canGroup && !singleScope && !printing && !all) return null;
  return (
    <div className="fleet-controls">
      {canGroup ? <FleetGroupControls view={view} results={results} onChange={onChange} /> : null}
      {singleScope ? (
        <div className="fleet-scope">
          <span className="hint">Only show: {singleScope.label}</span>
          <button type="button" className="link" onClick={() => onChange({ only: null })}>
            Show all groups
          </button>
        </div>
      ) : null}
      {printing ? <PrintingSort order={view.printOrder} onChange={onChange} /> : null}
      {all ? (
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
    <>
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
          {results.choices.map(({ key, label }) => (
            <option key={key} value={key}>
              {label}
            </option>
          ))}
        </Select>
      ) : null}
    </>
  );
}

function PrintingSort({ order, onChange }: { order: PrintOrder; onChange: ChangeFleet }) {
  return (
    <Select
      label="Sort printing jobs"
      className="fleet-sort"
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
