import type { CameraPreferences } from "../settings/preferences";
import type { FleetResults } from "./fleet";
import type { FleetPrinter } from "./fleet-printer";
import { reach } from "./printers";
import { type PrusaLink, snapshotSource } from "./prusa-links";

export type CameraCardMode = "tile" | "row" | "card";
export type CameraPlayback = "live" | "pause" | "snapshot" | "floating" | "offline" | "loading" | "unavailable";

export function cameraResults(
  results: FleetResults,
  showWithoutCamera: boolean,
  links?: ReadonlyMap<string, PrusaLink>,
) {
  if (showWithoutCamera) return results;
  const hasCamera = (printer: FleetPrinter) => printer.camera || snapshotSource(printer, links);
  const shown = results.shown.filter(hasCamera);
  const groups = results.groups
    .map((group) => ({ ...group, printers: group.printers.filter(hasCamera) }))
    .filter((group) => group.printers.length);
  return { ...results, shown, groups };
}

type PlaybackOptions = {
  results: FleetResults;
  preferences: Omit<CameraPreferences, "profileScope">;
  floating: string | null;
  loading: boolean;
  unavailable?: boolean;
  isHidden: (id: string) => boolean;
  isPlayed: (id: string) => boolean;
};

/** Use display order, including group order, and reserve one live slot for the floating feed. */
export function cameraPlayback(options: PlaybackOptions) {
  const { results, preferences, floating, isHidden } = options;
  const ordered = results.groups.length ? results.groups.flatMap((group) => group.printers) : results.shown;
  let slots = preferences.maxLiveFeeds - Number(floating !== null);
  const playback = new Map<string, CameraPlayback>();
  for (const printer of ordered) {
    if (!printer.camera || isHidden(printer.id)) continue;
    const state = scheduledPlayback(printer, options);
    playback.set(printer.id, state ?? (slots-- > 0 ? "live" : "snapshot"));
  }
  return playback;
}

/** A null result asks the fleet to allocate a slot in limited mode. */
function scheduledPlayback(printer: FleetPrinter, options: PlaybackOptions): CameraPlayback | null {
  const fixed = fixedPlayback(printer, options.floating, options.loading, options.unavailable);
  if (fixed) return fixed;
  switch (options.preferences.liveFeeds) {
    case "all":
      return "live";
    case "paused":
      return options.isPlayed(printer.id) ? "live" : "pause";
    case "limited":
      return null;
    default: {
      const mode: never = options.preferences.liveFeeds;
      return mode;
    }
  }
}

export function cameraOffline(printer: FleetPrinter) {
  // A Buddy3D is a separate LAN device, independent of the last cloud check.
  return !("snapshot" in printer) && reach(printer) === "offline";
}

function fixedPlayback(printer: FleetPrinter, floating: string | null, loading: boolean, unavailable?: boolean) {
  if (cameraOffline(printer)) return "offline";
  if (printer.id === floating) return "floating";
  if (unavailable) return "unavailable";
  if (loading) return "loading";
  // Render the shared unsupported-format message without spending a live slot.
  return printer.camera?.kind === "unsupported" ? "live" : null;
}
