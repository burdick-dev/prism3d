import "./workshop.css";
import { useRef } from "react";
import { Banner, Button, PageHeader } from "../ui";
import { FleetFloatingViewer } from "./cameras/fleet-floating-viewer";
import type { CardActions } from "./card/printer-card";
import { type FleetView, fleetResults } from "./data/fleet";
import type { Printer } from "./data/printers";
import { useCameraLayout } from "./data/use-camera-layout";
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
  const cameraLayout = useCameraLayout(fleet, results, display);
  const camerasButton = useRef<HTMLButtonElement>(null);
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
        results={cameraLayout.results}
        view={view}
        display={display}
        camerasHidden={results.shown.length - cameraLayout.results.shown.length}
        camerasButton={camerasButton}
        onChange={onChange}
      />
      {cameraLayout.retry && <CameraSettingsError retry={cameraLayout.retry} />}
      <FleetList
        printers={printers}
        results={cameraLayout.results}
        view={view}
        display={display}
        cameras={cameraLayout.playback}
        onChange={onChange}
        onAdd={onAdd}
        actionsFor={actionsFor}
      />
      <FleetFloatingViewer
        {...cameraLayout.floating}
        actionsFor={actionsFor}
        camerasButton={cameraLayout.playback ? camerasButton : undefined}
      />
    </>
  );
}

function CameraSettingsError({ retry }: { retry: () => void }) {
  return (
    <Banner>
      Could not read the Cameras settings.{" "}
      <button type="button" className="link" onClick={retry}>
        Try again
      </button>
    </Banner>
  );
}
