import "./workshop.css";
import { useEffect, useRef } from "react";
import { Banner, Button, PageHeader } from "../ui";
import { feedLight } from "./card/feed-controls";
import { FloatingCamera } from "./card/floating-camera";
import type { CardActions } from "./card/printer-card";
import { cameraPlayback, cameraResults } from "./data/camera-fleet";
import { defaultCameraPreferences, useCameraPreferences } from "./data/camera-preferences";
import { useCameraViewsHere } from "./data/camera-views";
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
  const cameraLayout = display.layout === "cameras";
  const cameraQuery = useCameraPreferences(cameraLayout);
  const preferences = cameraQuery.data ?? defaultCameraPreferences;
  const shown = cameraLayout ? cameraResults(results, preferences.showWithoutCamera) : results;
  const views = useCameraViewsHere();
  const floating = floatingPrinter(fleet, views?.floating)?.id ?? null;
  const cameras = cameraLayout
    ? {
        playback: cameraPlayback({
          results: shown,
          preferences,
          floating,
          loading: cameraQuery.isPending,
          unavailable: cameraQuery.isError,
          isHidden: (id) => {
            const mode = display.cameraCard(id);
            return mode === "row" || (mode === "card" && display.cameraMuted(id));
          },
          isPlayed: display.cameraPlayed,
        }),
        snapshotInterval: preferences.snapshotIntervalSeconds,
      }
    : undefined;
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
        results={shown}
        view={view}
        display={display}
        camerasHidden={results.shown.length - shown.shown.length}
        onChange={onChange}
      />
      {cameraLayout && cameraQuery.isError ? (
        <Banner>
          Could not read the Cameras settings.{" "}
          <button type="button" className="link" onClick={() => void cameraQuery.refetch()}>
            Try again
          </button>
        </Banner>
      ) : null}
      <FleetList
        printers={printers}
        results={shown}
        view={view}
        display={display}
        cameras={cameras}
        onChange={onChange}
        onAdd={onAdd}
        actionsFor={actionsFor}
      />
      <Floating printers={fleet} actionsFor={actionsFor} cameraLayout={cameraLayout} />
    </>
  );
}

/**
 * The floating viewer, while the printer it holds is reachable and has a camera. It stays when a
 * search or filter hides that printer's card, so the feed can still be closed.
 */
function Floating({
  printers,
  actionsFor,
  cameraLayout,
}: {
  printers: Printer[];
  actionsFor: (printer: Printer) => CardActions;
  cameraLayout: boolean;
}) {
  const views = useCameraViewsHere();
  const printer = floatingPrinter(printers, views?.floating);
  const restoreFocus = useRef<string | null>(null);
  const dock = views?.dock;
  const floating = views?.floating;
  const outsideFleet = views?.floatingFromFleet && !cameraLayout;
  useEffect(() => {
    if (outsideFleet || (floating && !printer)) dock?.();
    const id = restoreFocus.current;
    if (!id || floating) return;
    restoreFocus.current = null;
    const slot = document.querySelector(`[data-camera-printer="${CSS.escape(id)}"]`);
    const button = slot?.querySelector<HTMLElement>('[data-camera-focus="float"], [data-camera-focus="return"]');
    button?.focus({ preventScroll: true });
  }, [dock, outsideFleet, floating, printer]);
  if (!views || !printer || outsideFleet) return null;
  return (
    <FloatingCamera
      key={printer.id}
      printer={printer}
      light={feedLight(printer, actionsFor(printer).onControl)}
      onDock={() => {
        if (cameraLayout) restoreFocus.current = printer.id;
        views.dock();
      }}
    />
  );
}

function floatingPrinter(printers: readonly Printer[], floating: string | null | undefined) {
  return printers.find(
    (printer) =>
      printer.id === floating &&
      printer.camera &&
      printer.camera.kind !== "unsupported" &&
      reach(printer) !== "offline",
  );
}
