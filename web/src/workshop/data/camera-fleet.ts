import { useEffect, useState } from "react";
import type { CameraPreferences } from "./camera-preferences";
import type { FleetResults } from "./fleet";
import { type Printer, reach } from "./printers";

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
  return {
    cameraCard: (id: string) => cards.get(id) ?? "tile",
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

export function cameraResults(results: FleetResults, showWithoutCamera: boolean) {
  if (showWithoutCamera) return results;
  const shown = results.shown.filter((printer) => Boolean(printer.camera));
  const groups = results.groups
    .map((group) => ({ ...group, printers: group.printers.filter((printer) => Boolean(printer.camera)) }))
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
export function cameraPlayback({
  results,
  preferences,
  floating,
  loading,
  unavailable,
  isHidden,
  isPlayed,
}: PlaybackOptions) {
  const ordered = results.groups.length ? results.groups.flatMap((group) => group.printers) : results.shown;
  const limited = preferences.liveFeeds === "limited";
  let slots = preferences.maxLiveFeeds - Number(floating !== null);
  const playback = new Map<string, CameraPlayback>();
  for (const printer of ordered) {
    if (!printer.camera || isHidden(printer.id)) continue;
    const fixed = fixedPlayback(printer, floating, loading, unavailable);
    if (fixed) playback.set(printer.id, fixed);
    else if (preferences.liveFeeds === "paused" && !isPlayed(printer.id)) playback.set(printer.id, "pause");
    else if (limited && slots-- <= 0) playback.set(printer.id, "snapshot");
    else playback.set(printer.id, "live");
  }
  return playback;
}

function fixedPlayback(printer: Printer, floating: string | null, loading: boolean, unavailable?: boolean) {
  if (reach(printer) === "offline") return "offline";
  if (printer.id === floating) return "floating";
  if (unavailable) return "unavailable";
  if (loading) return "loading";
  // Render the shared unsupported-format message without spending a live slot.
  return printer.camera?.kind === "unsupported" ? "live" : null;
}
