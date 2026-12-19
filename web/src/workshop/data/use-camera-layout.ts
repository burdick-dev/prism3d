import { useEffect } from "react";
import { cameraPlayback, cameraResults } from "./camera-fleet";
import { defaultCameraPreferences, useCameraPreferences } from "./camera-preferences";
import { useCameraViewsHere } from "./camera-views";
import type { FleetResults } from "./fleet";
import { type Printer, reach } from "./printers";
import type { FleetDisplay } from "./use-fleet-display";

export function useCameraLayout(fleet: Printer[], results: FleetResults, display: FleetDisplay) {
  const enabled = display.layout === "cameras";
  const floating = useFloatingFeed(fleet, enabled);
  const { data, isPending, isError, refetch } = useCameraPreferences(enabled);
  if (!enabled) return { results, floating };

  const preferences = data ?? defaultCameraPreferences;
  const shown = cameraResults(results, preferences.showWithoutCamera);
  const playback = cameraPlayback({
    results: shown,
    preferences,
    floating: floating.printer?.id ?? null,
    loading: isPending,
    unavailable: isError,
    isHidden: display.cameraHidden,
    isPlayed: display.cameraPlayed,
  });
  return {
    results: shown,
    floating,
    playback: { playback, snapshotInterval: preferences.snapshotIntervalSeconds },
    retry: isError ? () => void refetch() : undefined,
  };
}

function useFloatingFeed(fleet: Printer[], inCameras: boolean) {
  const views = useCameraViewsHere();
  const id = views?.floating;
  const dock = views?.dock;
  const keep = inCameras || !views?.floatingFromFleet;
  const source = keep ? fleet.find((printer) => printer.id === id) : undefined;
  const camera = source?.camera;

  useEffect(() => {
    // Losing reach temporarily frees the live slot, but the viewer follows the same camera back.
    if (id && !camera) dock?.();
  }, [id, camera, dock]);

  return { printer: viewable(source), dock };
}

function viewable(printer?: Printer) {
  if (!printer?.camera || reach(printer) === "offline") return undefined;
  return printer.camera.kind === "unsupported" ? undefined : printer;
}
