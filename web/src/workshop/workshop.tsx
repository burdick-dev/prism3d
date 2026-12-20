import "./workshop.css";
import { useRef } from "react";
import { useAccess } from "../access";
import { Banner, Button, PageHeader } from "../ui";
import { FleetFloatingViewer } from "./cameras/fleet-floating-viewer";
import type { CardActions } from "./card/printer-card";
import { PrusaCard } from "./card/prusa-card";
import { type FleetView, fleetResults } from "./data/fleet";
import type { Printer } from "./data/printers";
import { useCameraLayout } from "./data/use-camera-layout";
import type { FleetDisplay } from "./data/use-fleet-display";
import { type PrusaFleet, usePrusaFleet } from "./data/use-prusa-fleet";
import { type ChangeFleet, FleetStatusFilters, FleetToolbar } from "./fleet-controls";
import { FleetList } from "./fleet-list";

type WorkshopProps = {
  printers: Printer[] | null;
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
      {hasPersonal && <PersonalFleet fleet={personal} />}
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
  const hasPersonal = personal.printers.length > 0;
  if (shared.printers?.length === 0) {
    if (personal.loading) return <p className="quiet">Loading printers.</p>;
    // Don't claim there are no printers when only the shared fleet is empty.
    if (hasPersonal || personal.retry) return null;
  }
  return (
    <>
      {hasPersonal && (
        <div className="section-head">
          <h2>Shared workshop printers</h2>
        </div>
      )}
      <SharedFleet {...shared} />
    </>
  );
}

function PersonalFleet({ fleet }: { fleet: PrusaFleet }) {
  return (
    <section aria-labelledby="prusa-heading">
      <div className="section-head">
        <h2 id="prusa-heading">Your Prusa Connect printers</h2>
        <p>Private to your profile. Manual refresh only, not a live feed.</p>
      </div>
      <div className="cards">
        {fleet.printers.map((printer) => (
          <PrusaCard key={`${printer.account_id}:${printer.id}:${printer.revision}`} printer={printer} fleet={fleet} />
        ))}
      </div>
    </section>
  );
}

function SharedFleet({ printers, view, display, onChange, onAdd, actionsFor }: WorkshopProps) {
  const fleet = printers ?? [];
  const results = fleetResults(fleet, view);
  const cameraLayout = useCameraLayout(fleet, results, display);
  const camerasButton = useRef<HTMLButtonElement>(null);
  return (
    <>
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
