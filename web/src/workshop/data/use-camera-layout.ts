import { createContext, useEffect } from "react";
import { cameraOffline, cameraPlayback, cameraResults } from "./camera-fleet";
import { defaultCameraPreferences, useCameraPreferences } from "./camera-preferences";
import { useCameraViewsHere } from "./camera-views";
import type { FleetResults } from "./fleet";
import type { FleetPrinter } from "./fleet-printer";
import type { PrusaLink } from "./prusa-links";
import type { FleetDisplay } from "./use-fleet-display";

/** Outside the fleet (e.g. setup preview) use the original transport. */
export const CameraRate = createContext<number | null>(0);

export function useCameraLayout(
  fleet: FleetPrinter[],
  results: FleetResults,
  display: FleetDisplay,
  links: ReadonlyMap<string, PrusaLink>,
) {
  const enabled = display.layout === "cameras";
  const floating = useFloatingFeed(fleet, enabled);
  const { data, isPending, isError, refetch } = useCameraPreferences(
    enabled || fleet.some((printer) => !!printer.camera),
  );
  const preferences = data ?? defaultCameraPreferences;
  // Wait for the first read. On failure, manual feeds can use the last known rate or Original.
  // Cameras tiles remain unavailable through cameraPlayback below.
  const maxFps = isPending ? null : preferences.maxFps;
  const retry = isError ? () => void refetch() : undefined;
  if (!enabled) return { results, floating, maxFps, retry };

  const shown = cameraResults(results, preferences.showWithoutCamera, links);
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
    playback: {
      playback,
      snapshotInterval: preferences.snapshotIntervalSeconds,
      hidden: results.shown.length - shown.shown.length,
    },
    maxFps,
    retry,
  };
}

function useFloatingFeed(fleet: FleetPrinter[], inCameras: boolean) {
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

function viewable(printer?: FleetPrinter) {
  if (!printer?.camera || cameraOffline(printer)) return undefined;
  return printer.camera.kind === "unsupported" ? undefined : printer;
}
