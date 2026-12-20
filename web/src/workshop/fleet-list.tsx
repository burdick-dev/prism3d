import { type ReactNode, useRef } from "react";
import { useAccess } from "../access";
import { useMasonry } from "../masonry";
import { Button } from "../ui";
import { CameraFleetItem } from "./cameras/camera-fleet-item";
import { type CardActions, PrinterCard } from "./card/printer-card";
import { canOperate } from "./data/access";
import type { CameraPlayback } from "./data/camera-fleet";
import { duration } from "./data/card-text";
import {
  estimatedPrintTotal,
  type FleetResults,
  type FleetView,
  isTotalOrder,
  printerCount,
  type StatusFilter,
} from "./data/fleet";
import type { Printer } from "./data/printers";
import type { FleetDisplay } from "./data/use-fleet-display";
import { type PrinterPowerReading, usePowerReadings } from "./data/use-power-readings";
import type { ChangeFleet } from "./fleet-controls";

type CardsProps = {
  actionsFor: (printer: Printer) => CardActions;
  readings: ReadonlyMap<string, PrinterPowerReading> | null;
  refreshPower: () => void;
  showPrintTotals: boolean;
  display: FleetDisplay;
  cameras?: { playback: ReadonlyMap<string, CameraPlayback>; snapshotInterval: number };
};

export function FleetList({
  printers,
  results,
  view,
  display,
  cameras,
  onAdd,
  onChange,
  actionsFor,
}: {
  printers: readonly Printer[] | null;
  results: FleetResults;
  view: FleetView;
  display: CardsProps["display"];
  cameras?: CardsProps["cameras"];
  onAdd: () => void;
  onChange: ChangeFleet;
  actionsFor: CardsProps["actionsFor"];
}) {
  const { readings, refresh } = usePowerReadings();
  if (printers === null) return <p className="quiet">Loading printers.</p>;
  const showPrintTotals = !results.searching && view.status === "printing" && isTotalOrder(view.printOrder);
  const cards = { actionsFor, readings, refreshPower: refresh, showPrintTotals, display, cameras };
  const emptySearch = printers.length > 0 && results.searching && results.shown.length === 0;
  return (
    <>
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
  const admin = useAccess().role === "admin";
  if (!hasPrinters) {
    return (
      <section className="empty">
        <h2>No printers yet</h2>
        {admin && <p>Add a printer to see its job and temperatures.</p>}
        {admin && (
          <Button type="button" onClick={onAdd}>
            Add printer
          </Button>
        )}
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
function Cards({
  shown,
  actionsFor,
  readings,
  refreshPower,
  showPrintTotals,
  display,
  cameras,
}: CardsProps & { shown: Printer[] }) {
  const access = useAccess();
  const grid = useRef<HTMLElement>(null);
  // A layout switch can replace every child without changing the printer IDs.
  useMasonry(grid, `${display.layout}:${shown.map((printer) => printer.id).join(" ")}`);
  return (
    <section
      ref={grid}
      className={cameras ? "camera-grid" : "cards"}
      onFocusCapture={display.keepLayoutForInteraction}
      onPointerDownCapture={display.keepLayoutForInteraction}
    >
      {shown.map((printer) => {
        const shared = {
          printer,
          printTotal: showPrintTotals ? totalLabel(printer) : undefined,
          actions: canOperate(access, printer) ? actionsFor(printer) : undefined,
          powerReading: readings?.get(printer.id),
          refreshPower,
        };
        return cameras ? (
          <CameraFleetItem
            key={printer.id}
            {...shared}
            display={display}
            playback={cameras.playback.get(printer.id) ?? "pause"}
            interval={cameras.snapshotInterval}
          />
        ) : (
          <PrinterCard key={printer.id} {...shared} disclosure={display.detailsFor(printer.id)} />
        );
      })}
    </section>
  );
}
