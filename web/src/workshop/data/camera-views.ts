import { createContext, useContext, useEffect, useRef, useState } from "react";
import { useCanFloatCamera } from "../cameras/camera-viewport";
import type { FleetPrinter } from "./fleet-printer";
import { availableControls, type Printer } from "./printers";

/**
 * Which cameras are being watched on the printers page (Figma frames 26 and 27). A watched
 * camera shows in its card, or in the floating viewer, which holds one printer at a time.
 */
export type CameraViews = {
  watching: (id: string) => boolean;
  floating: string | null;
  floatingFromFleet: boolean;
  /** Shows a printer's feed, or hides it wherever it is. */
  toggle: (printer: FleetPrinter) => void;
  /** Moves a watched feed into the floating viewer; any other printer there goes back to its card. */
  float: (id: string) => void;
  /** Moves an automatic feed without watching its card or switching its light on. */
  floatFromFleet: (id: string) => void;
  /** Returns the floating feed to its source. */
  dock: () => void;
};

export const CameraViewsContext = createContext<CameraViews | null>(null);

export function useCameraViewsHere() {
  return useContext(CameraViewsContext);
}

/** True only when the server accepted the command; `leaving` when the page is closing. */
export type SwitchLight = (printer: Printer, control: "light_on" | "light_off", leaving: boolean) => Promise<boolean>;

/**
 * A release waits for its own light-on answer. A new visit to the same feed waits for any prior
 * release, so an old light-off cannot overtake the new light-on.
 */
function useCameraLights(switchLight: SwitchLight) {
  const releases = useRef(new Map<string, (leaving?: boolean) => void>());
  const releasing = useRef(new Map<string, Promise<void>>());
  const switcher = useRef(switchLight);
  switcher.current = switchLight;

  useEffect(() => {
    const lights = releases.current;
    const releaseAll = (leaving: boolean) => {
      for (const release of lights.values()) release(leaving);
      lights.clear();
    };
    // Navigating away can replace the document without unmounting.
    const leaving = () => releaseAll(true);
    window.addEventListener("pagehide", leaving);
    return () => {
      window.removeEventListener("pagehide", leaving);
      releaseAll(false);
    };
  }, []);

  function turnOn(printer: Printer) {
    const before = releasing.current.get(printer.id) ?? Promise.resolve();
    let closed = false;
    const accepted = before.then(() => !closed && switcher.current(printer, "light_on", false)).catch(() => false);
    releases.current.set(printer.id, (leaving = false) => {
      closed = true;
      const cleanup = accepted
        .then(async (ok) => {
          if (ok) await switcher.current(printer, "light_off", leaving);
        })
        .catch(() => {});
      releasing.current.set(printer.id, cleanup);
    });
  }

  function release(id: string) {
    releases.current.get(id)?.();
    releases.current.delete(id);
  }

  return { turnOn, release };
}

export function useCameraViews(switchLight: SwitchLight): CameraViews {
  const [watched, setWatched] = useState<ReadonlySet<string>>(new Set());
  const [floating, setFloating] = useState<{ id: string; fromFleet: boolean } | null>(null);
  const canFloat = useCanFloatCamera();
  const lights = useCameraLights(switchLight);
  useEffect(() => {
    if (!canFloat) setFloating(null);
  }, [canFloat]);

  useEffect(() => {
    const restored = (event: PageTransitionEvent) => {
      if (!event.persisted) return;
      // pagehide already released any lights this visit switched on.
      setWatched(new Set());
      setFloating(null);
    };
    window.addEventListener("pageshow", restored);
    return () => window.removeEventListener("pageshow", restored);
  }, []);

  function toggle(printer: FleetPrinter) {
    const next = new Set(watched);
    if (next.has(printer.id)) {
      next.delete(printer.id);
      if (floating?.id === printer.id) setFloating(null);
      lights.release(printer.id);
    } else {
      next.add(printer.id);
      // `null` is a printer with no light Prism3D can switch.
      if (!("snapshot" in printer) && printer.light_on === false && availableControls(printer).automatic) {
        lights.turnOn(printer);
      }
    }
    setWatched(next);
  }

  return {
    watching: (id) => watched.has(id),
    floating: canFloat ? (floating?.id ?? null) : null,
    floatingFromFleet: canFloat && floating?.fromFleet === true,
    toggle,
    float: (id) => {
      if (canFloat && watched.has(id)) setFloating({ id, fromFleet: false });
    },
    floatFromFleet: (id) => {
      if (canFloat) setFloating({ id, fromFleet: true });
    },
    dock: () => setFloating(null),
  };
}
