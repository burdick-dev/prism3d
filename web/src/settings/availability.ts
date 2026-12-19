import { createContext, useCallback, useContext, useEffect, useState } from "react";
import type { Category } from "./paths";

type Section = "clients" | "spoolman" | "projects" | "proxies" | "tailscale" | "fleetDisplay" | "camerasView";
const initialOmissions = {
  clients: false,
  spoolman: false,
  projects: false,
  proxies: false,
  tailscale: false,
  fleetDisplay: false,
  camerasView: false,
};

export const SettingsAvailability = createContext<((section: Section, unavailable: boolean) => void) | null>(null);

export function useSettingsAvailability() {
  const [omitted, setOmitted] = useState(initialOmissions);
  const report = useCallback((section: Section, unavailable: boolean) => {
    setOmitted((previous) => (previous[section] === unavailable ? previous : { ...previous, [section]: unavailable }));
  }, []);
  const missing = {
    workshop: false,
    printers: omitted.fleetDisplay && omitted.camerasView,
    filament: omitted.clients && omitted.spoolman,
    projects: omitted.projects,
  } satisfies Record<Category, boolean>;
  return { report, missing, omitted };
}

/** Use the same service result that hides a section; the category makes no extra requests. */
export function useSectionAvailability(section: Section, unavailable: boolean) {
  const report = useContext(SettingsAvailability);
  useEffect(() => report?.(section, unavailable), [report, section, unavailable]);
}
