import { type ReactNode, useRef } from "react";
import { Button } from "../ui";
import { type CardActions, PrinterCard } from "./card/printer-card";
import { duration } from "./data/card-text";
import { estimatedPrintTotal, type FleetResults, type FleetView, isTotalOrder, type StatusFilter } from "./data/fleet";
import { useMasonry } from "./data/masonry";
import type { Printer } from "./data/printers";
import { type PrinterPowerReading, usePowerReadings } from "./data/use-power-readings";
import { type ChangeFleet, FleetResultControls } from "./fleet-controls";

type CardsProps = {
  actionsFor: (printer: Printer) => CardActions;
  readings: ReadonlyMap<string, PrinterPowerReading> | null;
  refreshPower: () => void;
  showPrintTotals: boolean;
};

export function FleetList({
  printers,
  results,
  view,
  onAdd,
  onChange,
  actionsFor,
}: {
  printers: readonly Printer[] | null;
  results: FleetResults;
  view: FleetView;
  onAdd: () => void;
  onChange: ChangeFleet;
  actionsFor: CardsProps["actionsFor"];
}) {
  const { readings, refresh } = usePowerReadings();
  if (printers === null) return <p className="quiet">Loading printers.</p>;
  const showPrintTotals = !results.searching && view.status === "printing" && isTotalOrder(view.printOrder);
  const cards = { actionsFor, readings, refreshPower: refresh, showPrintTotals };
  const emptySearch = printers.length > 0 && results.searching && results.shown.length === 0;
  return (
    <>
      {printers.length ? <ResultsHeading results={results} view={view} onChange={onChange} /> : null}
      {emptySearch ? null : results.shown.length === 0 ? (
        <FleetEmpty hasPrinters={printers.length > 0} results={results} view={view} onAdd={onAdd} onChange={onChange} />
      ) : results.groups.length ? (
        <div className="fleet-groups">
          {results.groups.map(({ key, label, printers }) => (
            <section key={key} aria-label={label}>
              <h2>
                {label} <span>· {printerCount(printers.length)}</span>
              </h2>
              <Cards shown={printers} {...cards} />
            </section>
          ))}
        </div>
      ) : (
        <Cards shown={results.shown} {...cards} />
      )}
    </>
  );
}

function printerCount(count: number) {
  return `${count} ${count === 1 ? "printer" : "printers"}`;
}

function ResultsHeading({
  results,
  view,
  onChange,
}: {
  results: FleetResults;
  view: FleetView;
  onChange: ChangeFleet;
}) {
  const emptySearch = results.searching && results.shown.length === 0;
  const printing = !results.searching && view.status === "printing";
  const count = printerCount(results.shown.length);
  const suffix = results.searching ? " found" : printing ? " printing" : "";
  return (
    <div className={emptySearch ? "empty" : "fleet-results"}>
      <h2 aria-live="polite">{emptySearch ? "No matching printers" : `${count}${suffix}`}</h2>
      {emptySearch ? <p>Try another printer name or model.</p> : null}
      <FleetResultControls view={view} results={results} onChange={onChange} />
    </div>
  );
}

const emptyStatus: Record<StatusFilter, string> = {
  all: "No matching printers",
  attention: "No printers need attention",
  printing: "No printers are printing",
  idle: "No idle printers",
  offline: "No offline printers",
};

const groupLabels = { none: "groups", model: "models", brand: "brands", location: "locations" };

function FleetEmpty({
  hasPrinters,
  results,
  view,
  onAdd,
  onChange,
}: {
  hasPrinters: boolean;
  results: FleetResults;
  view: FleetView;
  onAdd: () => void;
  onChange: ChangeFleet;
}) {
  if (!hasPrinters) {
    return (
      <section className="empty">
        <h2>No printers yet</h2>
        <p>Add a printer to see its job and temperatures.</p>
        <Button type="button" onClick={onAdd}>
          Add printer
        </Button>
      </section>
    );
  }
  if (results.only) {
    return (
      <EmptyMatches detail={`No printers in ${results.only.label} match this view.`}>
        <button type="button" className="fleet-clear" onClick={() => onChange({ only: null })}>
          Show all {groupLabels[view.groupBy]}
        </button>
      </EmptyMatches>
    );
  }
  return (
    <section className="empty">
      <h2>{emptyStatus[view.status]}</h2>
      {view.status === "all" && view.hideOffline ? (
        <button type="button" className="fleet-clear" onClick={() => onChange({ hideOffline: false })}>
          Show offline printers
        </button>
      ) : null}
    </section>
  );
}

function EmptyMatches({ detail, children }: { detail: string; children?: ReactNode }) {
  return (
    <section className="empty">
      <h2>No matching printers</h2>
      <p>{detail}</p>
      {children}
    </section>
  );
}

function totalLabel(printer: Printer) {
  const total = estimatedPrintTotal(printer);
  return total === null ? "Estimated total unavailable" : `Estimated total: ${duration(total)}`;
}

/** The cards stay in reading order, even when a group has several masonry columns. */
function Cards({ shown, actionsFor, readings, refreshPower, showPrintTotals }: CardsProps & { shown: Printer[] }) {
  const grid = useRef<HTMLElement>(null);
  useMasonry(grid, shown.map((printer) => printer.id).join(" "));
  return (
    <section ref={grid} className="cards">
      {shown.map((printer) => (
        <PrinterCard
          key={printer.id}
          printer={printer}
          printTotal={showPrintTotals ? totalLabel(printer) : undefined}
          actions={actionsFor(printer)}
          powerReading={readings?.get(printer.id)}
          refreshPower={refreshPower}
        />
      ))}
    </section>
  );
}
