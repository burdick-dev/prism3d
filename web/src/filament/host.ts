import { createContext, useContext } from "react";

/** The deployment selects the shell. An unavailable workshop API never changes the host. */
export const StandaloneFilament = createContext(false);

export function useStandaloneFilament() {
  return useContext(StandaloneFilament);
}

// A local deployment has inventory and sign-in today. Climate (#492) and
// personal AI (#493) can be added independently of the printer integration.
const workshop = { product: "prism3d", printers: true, climate: true, invoiceAi: true } as const;
const selfHosted = { product: "filament", printers: false, climate: false, invoiceAi: false } as const;

export function useFilamentCapabilities() {
  return useStandaloneFilament() ? selfHosted : workshop;
}
