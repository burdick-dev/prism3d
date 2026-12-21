import { useEffect, useState } from "react";
import type { CameraPreferences } from "./camera-preferences";
import type { FleetResults } from "./fleet";
import type { FleetPrinter } from "./fleet-printer";
import { reach } from "./printers";
import { type PrusaLink, snapshotSource } from "./prusa-links";

export type CameraCardMode = "tile" | "row" | "card";
export type CameraPlayback = "live" | "pause" | "snapshot" | "floating" | "offline" | "loading" | "unavailable";

export function useCameraVisit() {
  const [cards, setCards] = useState<ReadonlyMap<string, CameraCardMode>>(() => new Map());
  const [played, setPlayed] = useState<ReadonlySet<string>>(() => new Set());
  const [muted, setMuted] = useState<ReadonlySet<string>>(() => new Set());
  useEffect(() => {
    function restore(event: PageTransitionEvent) {
      if (!event.persisted) return;
      setCards(new Map());
      setPlayed(new Set());
      setMuted(new Set());
    }
    window.addEventListener("pageshow", restore);
    return () => window.removeEventListener("pageshow", restore);
  }, []);
  function cameraCard(id: string) {
    return cards.get(id) ?? "tile";
  }
  function cameraHidden(id: string) {
    const mode = cameraCard(id);
    return mode === "row" || (mode === "card" && muted.has(id));
  }
  return {
    cameraCard,
    cameraHidden,
    show: (id: string, mode: CameraCardMode) => setCards((previous) => new Map(previous).set(id, mode)),
    cameraPlayed: (id: string) => played.has(id),
    playCamera: (id: string) => setPlayed((previous) => new Set(previous).add(id)),
    cameraMuted: (id: string) => muted.has(id),
    toggleCameraMedia: (id: string) =>
      setMuted((previous) => {
        const next = new Set(previous);
        if (!next.delete(id)) next.add(id);
        return next;
      }),
  };
}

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
  preferences: CameraPreferences;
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
