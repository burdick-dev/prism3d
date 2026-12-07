import { fleetCounts, visiblePrinters, type Printer } from "./printers";
import { PrinterCard } from "./printer-card";
import { Button, Count, PageHeader } from "../ui";

export function Workshop({
  printers,
  query,
  hideOffline,
  onQuery,
  onHideOffline,
  onAdd,
  onEdit,
  onRemove,
}: {
  printers: Printer[] | null;
  query: string;
  hideOffline: boolean;
  onQuery: (value: string) => void;
  onHideOffline: (value: boolean) => void;
  onAdd: () => void;
  onEdit: (printer: Printer) => void;
  onRemove: (printer: Printer) => void;
}) {
  const counts = fleetCounts(printers ?? []);
  const shown = visiblePrinters(printers ?? [], query, hideOffline);
  return (
    <>
      <PageHeader
        title="Printers"
        detail="A live view of the machines in your workshop."
        action={
          <Button type="button" onClick={onAdd}>
            Add printer
          </Button>
        }
      />
      <section className="counts" aria-label="Fleet">
        <Count label="Printing" value={counts.printing} />
        <Count label="Idle" value={counts.idle} />
        <Count label="Offline" value={counts.offline} />
      </section>
      <div className="tools">
        <input
          value={query}
          onChange={(event) => onQuery(event.target.value)}
          placeholder="Find a printer"
          aria-label="Find a printer"
        />
        <label className="toggle">
          <input
            type="checkbox"
            checked={hideOffline}
            onChange={(event) => onHideOffline(event.target.checked)}
          />
          Hide offline
        </label>
      </div>
      <PrinterList printers={printers} shown={shown} onAdd={onAdd} onEdit={onEdit} onRemove={onRemove} />
    </>
  );
}

function PrinterList({
  printers,
  shown,
  onAdd,
  onEdit,
  onRemove,
}: {
  printers: Printer[] | null;
  shown: Printer[];
  onAdd: () => void;
  onEdit: (printer: Printer) => void;
  onRemove: (printer: Printer) => void;
}) {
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
  return (
    <section className="cards">
      {shown.map((printer) => (
        <PrinterCard
          key={printer.id}
          printer={printer}
          onEdit={() => onEdit(printer)}
          onRemove={() => onRemove(printer)}
        />
      ))}
    </section>
  );
}
