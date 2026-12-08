import { createContext, useContext, useEffect, useRef, useState } from "react";
import type { Printer } from "./printers";

/**
 * Which cameras are being watched on the printers page (Figma frames 26 and 27). A watched
 * camera shows in its card, or in the floating viewer, which holds one printer at a time.
 */
export type CameraViews = {
  watching: (id: string) => boolean;
  floating: string | null;
  /** Shows a printer's feed, or hides it wherever it is. */
  toggle: (printer: Printer) => void;
  /** Moves a watched feed into the floating viewer; any other printer there goes back to its card. */
  float: (id: string) => void;
  /** Puts the floating feed back in its card. */
  dock: () => void;
};

export const CameraViewsContext = createContext<CameraViews | null>(null);

export function useCameraViewsHere() {
  return useContext(CameraViewsContext);
}

export type SwitchLight = (printer: Printer, control: "light_on" | "light_off") => void;

/**
 * Opening a feed turns the printer's light on if it is off. Hiding the feed, or leaving the page,
 * turns it off again, but only if the feed turned it on.
 */
export function useCameraViews(switchLight: SwitchLight): CameraViews {
  const [watched, setWatched] = useState<ReadonlySet<string>>(new Set());
  const [floating, setFloating] = useState<string | null>(null);
  /** Printers whose light a feed turned on. */
  const lit = useRef(new Map<string, Printer>());
  const switcher = useRef(switchLight);
  switcher.current = switchLight;

  useEffect(() => {
    const turnedOn = lit.current;
    return () => {
      for (const printer of turnedOn.values()) switcher.current(printer, "light_off");
      turnedOn.clear();
    };
  }, []);

  function toggle(printer: Printer) {
    const next = new Set(watched);
    if (next.has(printer.id)) {
      next.delete(printer.id);
      if (floating === printer.id) setFloating(null);
      if (lit.current.delete(printer.id)) switchLight(printer, "light_off");
    } else {
      next.add(printer.id);
      // `null` is a printer with no light Prism3D can switch.
      if (printer.light_on === false) {
        lit.current.set(printer.id, printer);
        switchLight(printer, "light_on");
      }
    }
    setWatched(next);
  }

  return {
    watching: (id) => watched.has(id),
    floating,
    toggle,
    float: (id) => watched.has(id) && setFloating(id),
    dock: () => setFloating(null),
  };
}
