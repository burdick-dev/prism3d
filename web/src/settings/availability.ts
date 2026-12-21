import { createContext, useCallback, useContext, useEffect, useState } from "react";
import { useFilamentCapabilities, useStandaloneFilament } from "../filament/host";
import type { Category } from "./paths";

type Section = keyof typeof initialOmissions;
const initialOmissions = {
  clients: false,
  spoolman: false,
  projects: false,
  community: false,
  proxies: false,
  tailscale: false,
  fleetDisplay: false,
  camerasView: false,
  printHistory: false,
};

export const SettingsAvailability = createContext<((section: Section, unavailable: boolean) => void) | null>(null);

export function useSettingsAvailability(admin: boolean) {
  const [omitted, setOmitted] = useState(initialOmissions);
  const report = useCallback((section: Section, unavailable: boolean) => {
    setOmitted((previous) => (previous[section] === unavailable ? previous : { ...previous, [section]: unavailable }));
  }, []);
  // Host and permission determine what mounts. The bundle also omits optional sections after loading.
  const { product, printers, invoiceAi } = useFilamentCapabilities();
  const supported = { workshop: true, printers, filament: invoiceAi || admin, projects: product === "prism3d" };
  return { report, supported, missing: missingCategories(supported, omitted, admin), omitted };
}

function missingCategories(supported: Record<Category, boolean>, omitted: typeof initialOmissions, admin: boolean) {
  const printerSections = [omitted.fleetDisplay, omitted.camerasView];
  if (admin) printerSections.push(omitted.printHistory);
  return {
    workshop: false,
    printers: !supported.printers || printerSections.every(Boolean),
    filament: !supported.filament || (omitted.clients && omitted.spoolman),
    projects: !supported.projects || (omitted.projects && omitted.community),
  };
}

/** Use the same service result that hides a section; the category makes no extra requests. */
export function useSectionAvailability(section: Section, unavailable: boolean) {
  const report = useContext(SettingsAvailability);
  useEffect(() => report?.(section, unavailable), [report, section, unavailable]);
}

/** A 404 can omit an optional integration in the bundle, not a section provided by Filament itself. */
export function useFilamentSection(unread: string) {
  const standalone = useStandaloneFilament();
  const [hidden, setHidden] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const hide = useCallback(() => {
    if (standalone) setError(unread);
    else setHidden(true);
  }, [standalone, unread]);
  return { hidden, hide, error, setError };
}
