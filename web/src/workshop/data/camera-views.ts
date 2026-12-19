import { createContext, useContext, useEffect, useRef, useState } from "react";
import { useCanFloatCamera } from "../cameras/camera-viewport";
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
  toggle: (printer: Printer) => void;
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

/** Sends a light control; `leaving` when the page is closing. */
export type SwitchLight = (printer: Printer, control: "light_on" | "light_off", leaving: boolean) => Promise<unknown>;

/**
 * Opening a feed turns the printer's light on if it is off. Hiding the feed, or leaving the page,
 * turns it off again, but only if the feed turned it on. Each printer's light requests go one after
 * another, so a quick open and close can't arrive out of order and leave the light on.
 */
export function useCameraViews(switchLight: SwitchLight): CameraViews {
  const [watched, setWatched] = useState<ReadonlySet<string>>(new Set());
  const [floating, setFloating] = useState<{ id: string; fromFleet: boolean } | null>(null);
  const canFloat = useCanFloatCamera();
  useEffect(() => {
    if (!canFloat) setFloating(null);
  }, [canFloat]);
  /** Printers whose light a feed turned on. */
  const lit = useRef(new Map<string, Printer>());
  const switcher = useRef(switchLight);
  switcher.current = switchLight;
  const queues = useRef(new Map<string, Promise<unknown>>());

  function send(printer: Printer, control: "light_on" | "light_off", leaving = false) {
    const before = queues.current.get(printer.id) ?? Promise.resolve();
    const next = before.then(() => switcher.current(printer, control, leaving)).catch(() => {});
    queues.current.set(printer.id, next);
  }
  const sendRef = useRef(send);
  sendRef.current = send;

  useEffect(() => {
    const turnedOn = lit.current;
    // A link to another page replaces the document without unmounting, so the light goes off as the
    // page closes, with a request that outlives it. It still waits its turn behind a light on.
    const leaving = () => {
      for (const printer of turnedOn.values()) sendRef.current(printer, "light_off", true);
      turnedOn.clear();
    };
    const restored = (event: PageTransitionEvent) => {
      if (!event.persisted) return;
      // pagehide already released any lights this visit switched on.
      setWatched(new Set());
      setFloating(null);
    };
    window.addEventListener("pagehide", leaving);
    window.addEventListener("pageshow", restored);
    return () => {
      window.removeEventListener("pagehide", leaving);
      window.removeEventListener("pageshow", restored);
      for (const printer of turnedOn.values()) sendRef.current(printer, "light_off");
      turnedOn.clear();
    };
  }, []);

  function toggle(printer: Printer) {
    const next = new Set(watched);
    if (next.has(printer.id)) {
      next.delete(printer.id);
      if (floating?.id === printer.id) setFloating(null);
      if (lit.current.delete(printer.id)) send(printer, "light_off");
    } else {
      next.add(printer.id);
      // `null` is a printer with no light Prism3D can switch.
      if (printer.light_on === false && availableControls(printer).automatic) {
        lit.current.set(printer.id, printer);
        send(printer, "light_on");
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
