import "./workshop.css";
import { Button, PageHeader } from "../ui";
import { feedLight } from "./card/feed-controls";
import { FloatingCamera } from "./card/floating-camera";
import type { CardActions } from "./card/printer-card";
import { useCameraViewsHere } from "./data/camera-views";
import { aboutCamera } from "./data/errors";
import { type FleetView, fleetResults } from "./data/fleet";
import { type Printer, reach } from "./data/printers";
import type { FleetDisplay } from "./data/use-fleet-display";
import { type ChangeFleet, FleetStatusFilters, FleetToolbar } from "./fleet-controls";
import { FleetList } from "./fleet-list";

export function Workshop({
  printers,
  view,
  display,
  onChange,
  onAdd,
  actionsFor,
}: {
  printers: Printer[] | null;
  view: FleetView;
  display: FleetDisplay;
  onChange: ChangeFleet;
  onAdd: () => void;
  actionsFor: (printer: Printer) => CardActions;
}) {
  const fleet = printers ?? [];
  const results = fleetResults(fleet, view);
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
      <FleetStatusFilters printers={fleet} selected={view.status} searching={results.searching} onChange={onChange} />
      <FleetToolbar
        hasPrinters={fleet.length > 0}
        results={results}
        view={view}
        display={display}
        onChange={onChange}
      />
      <FleetList
        printers={display.ready ? printers : null}
        results={results}
        view={view}
        detailsFor={display.detailsFor}
        onChange={onChange}
        onAdd={onAdd}
        actionsFor={actionsFor}
      />
      <Floating printers={fleet} actionsFor={actionsFor} />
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
