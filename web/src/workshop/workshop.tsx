import "./workshop.css";
import "./printer-actions.css";
import { useEffect, useReducer, useRef } from "react";
import { useAccess } from "../access";
import { Banner, Button, PageHeader } from "../ui";
import { FleetFloatingViewer } from "./cameras/fleet-floating-viewer";
import type { CardActions } from "./card/printer-card";
import { PrusaConnections } from "./card/prusa-connections";
import { type FleetView, fleetResults } from "./data/fleet";
import type { Printer, PrinterModel } from "./data/printers";
import { combineFleet } from "./data/prusa-links";
import { CameraRate, useCameraLayout } from "./data/use-camera-layout";
import type { FleetDisplay } from "./data/use-fleet-display";
import { type PrusaFleet, usePrusaFleet } from "./data/use-prusa-fleet";
import { usePrusaPoll } from "./data/use-prusa-poll";
import { type ChangeFleet, FleetStatusFilters, FleetToolbar } from "./fleet-controls";
import { FleetList } from "./fleet-list";

type WorkshopProps = {
  printers: Printer[] | null;
  models: PrinterModel[] | null;
  view: FleetView;
  display: FleetDisplay;
  onChange: ChangeFleet;
  onAdd: () => void;
  onLinkCloud: (id: string) => void;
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
            <div className="printer-actions">
              <a href="/timelapses">Timelapses</a>
              <Button type="button" className="add" aria-label="Add printer" onClick={props.onAdd}>
                <span className="long">Add printer</span>
                <span className="short">+ Add</span>
              </Button>
            </div>
          )
        }
      />
      <WorkshopFleet shared={props} personal={personal} />
      {personal.retry && (
        <Banner code="prusa_list_unavailable">
          Could not load your Prusa Connect printers.{" "}
          <button type="button" className="link" onClick={personal.retry}>
            Try again
          </button>
        </Banner>
      )}
    </>
  );
}

/** Expire private readings even if polling returns identical data or stalls. */
function useReadingExpiry(expires: number) {
  const [, expire] = useReducer((tick: number) => tick + 1, 0);
  useEffect(() => {
    if (!Number.isFinite(expires)) return;
    const timer = setTimeout(expire, Math.max(0, expires - Date.now()));
    return () => clearTimeout(timer);
  }, [expires]);
}

function WorkshopFleet({ shared, personal }: { shared: WorkshopProps; personal: PrusaFleet }) {
  const { printers, models, view, display, onChange, onAdd, actionsFor } = shared;
  // Combine only for display. Private snapshots never join the workshop query or shared controls.
  const { fleet, links, expires } = combineFleet(printers, personal.printers, models);
  useReadingExpiry(expires);
  const results = fleetResults(fleet, view);
  const cameraLayout = useCameraLayout(fleet, results, display, links);
  const camerasButton = useRef<HTMLButtonElement>(null);
  const localActions = (printer: Printer) => actionsFor(links.get(printer.id)?.local ?? printer);
  if (!fleet.length && personal.retry) return null;
  return (
    <PrusaConnections
      links={links}
      fleet={personal}
      models={models}
      onLinkCloud={shared.onLinkCloud}
      actionsFor={actionsFor}
    >
      <FleetStatusFilters printers={fleet} selected={view.status} searching={results.searching} onChange={onChange} />
      <CloudUpdates fleet={fleet} personal={personal} />
      <FleetToolbar
        hasPrinters={fleet.length > 0}
        results={cameraLayout.results}
        view={view}
        display={display}
        camerasHidden={cameraLayout.playback?.hidden}
        camerasButton={camerasButton}
        onChange={onChange}
      />
      {cameraLayout.retry && <CameraSettingsError retry={cameraLayout.retry} maxFps={cameraLayout.maxFps} />}
      <CameraRate.Provider value={cameraLayout.maxFps}>
        <FleetList
          printers={!fleet.length && (!printers || personal.loading) ? null : fleet}
          personal={personal}
          results={cameraLayout.results}
          view={view}
          display={display}
          cameras={cameraLayout.playback}
          onChange={onChange}
          onAdd={onAdd}
          actionsFor={localActions}
        />
        <FleetFloatingViewer
          {...cameraLayout.floating}
          actionsFor={localActions}
          camerasButton={cameraLayout.playback ? camerasButton : undefined}
        />
      </CameraRate.Provider>
    </PrusaConnections>
  );
}

function CloudUpdates({ fleet, personal }: { fleet: ReturnType<typeof combineFleet>["fleet"]; personal: PrusaFleet }) {
  const failed = usePrusaPoll(fleet, personal);
  return failed ? <Banner>Prusa Connect could not update. Showing the last saved status.</Banner> : null;
}

function CameraSettingsError({ retry, maxFps }: { retry: () => void; maxFps: number | null }) {
  return (
    <Banner>
      Could not read the Cameras settings. Feeds you open in Cards or Compact{" "}
      {maxFps ? `are limited to ${maxFps} fps.` : "use the Original frame rate."}{" "}
      <button type="button" className="link" onClick={retry}>
        Try again
      </button>
    </Banner>
  );
}
