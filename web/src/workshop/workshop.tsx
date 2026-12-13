import "./workshop.css";
import { useRef } from "react";
import { Button, Count, PageHeader } from "../ui";
import { feedLight } from "./card/feed-controls";
import { FloatingCamera } from "./card/floating-camera";
import { type CardActions, PrinterCard } from "./card/printer-card";
import { useCameraViewsHere } from "./data/camera-views";
import { aboutCamera } from "./data/errors";
import { useMasonry } from "./data/masonry";
import { fleetCounts, type Printer, reach, visiblePrinters } from "./data/printers";
import { type PrinterPowerReading, usePowerReadings } from "./data/use-power-readings";

export function Workshop({
  printers,
  query,
  hideOffline,
  onQuery,
  onHideOffline,
  onAdd,
  actionsFor,
}: {
  printers: Printer[] | null;
  query: string;
  hideOffline: boolean;
  onQuery: (value: string) => void;
  onHideOffline: (value: boolean) => void;
  onAdd: () => void;
  actionsFor: (printer: Printer) => CardActions;
}) {
  const counts = fleetCounts(printers ?? []);
  const shown = visiblePrinters(printers ?? [], query, hideOffline);
  return (
    <>
      <PageHeader
        title="Printers"
        detail="A live view of the machines in your workshop."
        action={
          <Button type="button" className="add" aria-label="Add printer" onClick={onAdd}>
            <span className="long">Add printer</span>
            <span className="short">+ Add</span>
          </Button>
        }
      />
      <section className="counts" aria-label="Fleet">
        <Count label="Printing" tone="printing" value={counts.printing} />
        <Count label="Needs attention" short="Attention" tone="attention" value={counts.attention} />
        <Count label="Idle" tone="idle" value={counts.idle} />
        <Count label="Offline" tone="offline" value={counts.offline} />
      </section>
      <div className="tools">
        <input
          value={query}
          onChange={(event) => onQuery(event.target.value)}
          placeholder="Find a printer"
          aria-label="Find a printer"
        />
        <label className="toggle">
          <input type="checkbox" checked={hideOffline} onChange={(event) => onHideOffline(event.target.checked)} />
          Hide offline
        </label>
      </div>
      <PrinterList printers={printers} shown={shown} onAdd={onAdd} actionsFor={actionsFor} />
      <Floating printers={printers ?? []} actionsFor={actionsFor} />
    </>
  );
}

/**
 * The floating viewer, while the printer it holds is reachable and has a camera. It stays when a
 * search or filter hides that printer's card, so the feed can still be closed.
 */
function Floating({ printers, actionsFor }: { printers: Printer[]; actionsFor: (printer: Printer) => CardActions }) {
  const views = useCameraViewsHere();
  const printer = printers.find((each) => each.id === views?.floating);
  if (!views || !printer?.camera || reach(printer) === "offline") return null;
  return (
    <FloatingCamera
      key={printer.id}
      printerId={printer.id}
      name={printer.name}
      camera={printer.camera}
      light={feedLight(printer, actionsFor(printer).onControl)}
      message={printer.errors?.find(aboutCamera)}
      onDock={views.dock}
    />
  );
}

function PrinterList({
  printers,
  shown,
  onAdd,
  actionsFor,
}: {
  printers: Printer[] | null;
  shown: Printer[];
  onAdd: () => void;
  actionsFor: (printer: Printer) => CardActions;
}) {
  const { readings, refresh } = usePowerReadings();
  if (printers === null) return <p className="quiet">Loading printers.</p>;
  if (shown.length === 0) {
    const empty = printers.length === 0;
    return (
      <section className="empty">
        <h2>{empty ? "No printers yet" : "No matching printers"}</h2>
        <p>
          {empty
            ? "Add a Moonraker printer to see its job and temperatures."
            : "Try another name, or show the offline printers."}
        </p>
        {empty ? (
          <Button type="button" onClick={onAdd}>
            Add printer
          </Button>
        ) : null}
      </section>
    );
  }
  return <Cards shown={shown} actionsFor={actionsFor} readings={readings} refreshPower={refresh} />;
}

/** The cards, packed into masonry columns; the list order is the reading order. */
function Cards({
  shown,
  actionsFor,
  readings,
  refreshPower,
}: {
  shown: Printer[];
  actionsFor: (printer: Printer) => CardActions;
  readings: ReadonlyMap<string, PrinterPowerReading> | null;
  refreshPower: () => void;
}) {
  const grid = useRef<HTMLElement>(null);
  useMasonry(grid, shown.map((printer) => printer.id).join(" "));
  return (
    <section ref={grid} className="cards">
      {shown.map((printer) => (
        <PrinterCard
          key={printer.id}
          printer={printer}
          actions={actionsFor(printer)}
          powerReading={readings?.get(printer.id)}
          refreshPower={refreshPower}
        />
      ))}
    </section>
  );
}
