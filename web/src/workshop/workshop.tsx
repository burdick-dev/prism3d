import "./workshop.css";
import { useRef } from "react";
import { useAccess } from "../access";
import { Banner, Button, PageHeader } from "../ui";
import { FleetFloatingViewer } from "./cameras/fleet-floating-viewer";
import type { CardActions } from "./card/printer-card";
import { type FleetView, fleetResults } from "./data/fleet";
import { personalPrinter } from "./data/fleet-printer";
import type { Printer, PrinterModel } from "./data/printers";
import { useCameraLayout } from "./data/use-camera-layout";
import type { FleetDisplay } from "./data/use-fleet-display";
import { type PrusaFleet, usePrusaFleet } from "./data/use-prusa-fleet";
import { type ChangeFleet, FleetStatusFilters, FleetToolbar } from "./fleet-controls";
import { FleetList } from "./fleet-list";

type WorkshopProps = {
  printers: Printer[] | null;
  models: PrinterModel[] | null;
  view: FleetView;
  display: FleetDisplay;
  onChange: ChangeFleet;
  onAdd: () => void;
  actionsFor: (printer: Printer) => CardActions;
};

export function Workshop(props: WorkshopProps) {
  const admin = useAccess().role === "admin";
  const personal = usePrusaFleet();
  const hasPersonal = personal.printers.length > 0;
  return (
    <>
      <PageHeader
        title="Printers"
        detail={hasPersonal ? undefined : "A live view of the machines in your workshop."}
        action={
          admin && (
            <Button type="button" className="add" aria-label="Add printer" onClick={props.onAdd}>
              <span className="long">Add printer</span>
              <span className="short">+ Add</span>
            </Button>
          )
        }
      />
      <WorkshopFleet shared={props} personal={personal} />
      {personal.retry && (
        <Banner>
          Could not load your Prusa Connect printers.{" "}
          <button type="button" className="link" onClick={personal.retry}>
            Try again
          </button>
        </Banner>
      )}
    </>
  );
}

function WorkshopFleet({ shared, personal }: { shared: WorkshopProps; personal: PrusaFleet }) {
  const { printers, models, view, display, onChange, onAdd, actionsFor } = shared;
  // Combine only for display. Private snapshots never join the workshop query or shared controls.
  const fleet = [...(printers ?? []), ...personal.printers.map((printer) => personalPrinter(printer, models))];
  const results = fleetResults(fleet, view);
  const cameraLayout = useCameraLayout(fleet, results, display);
  const camerasButton = useRef<HTMLButtonElement>(null);
  if (!fleet.length && personal.retry) return null;
  return (
    <>
      <FleetStatusFilters printers={fleet} selected={view.status} searching={results.searching} onChange={onChange} />
      <FleetToolbar
        hasPrinters={fleet.length > 0}
        results={cameraLayout.results}
        view={view}
        display={display}
        camerasHidden={cameraLayout.playback?.hidden}
        camerasButton={camerasButton}
        onChange={onChange}
      />
      {cameraLayout.retry && <CameraSettingsError retry={cameraLayout.retry} />}
      <FleetList
        printers={!fleet.length && (!printers || personal.loading) ? null : fleet}
        personal={personal}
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
