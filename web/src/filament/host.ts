import { createContext, useContext } from "react";

type Capabilities = {
  product: "prism3d" | "filament";
  printers: boolean;
  climate: boolean;
  invoiceAi: boolean;
};

// The host installs the AI routes independently of whether it can keep credentials.
export const workshop: Capabilities = { product: "prism3d", printers: true, climate: true, invoiceAi: true };
export const selfHosted: Capabilities = { product: "filament", printers: false, climate: false, invoiceAi: true };

/** The deployment selects the shell. An unavailable workshop API never changes the host. */
export const FilamentHost = createContext(workshop);

export function useFilamentCapabilities() {
  return useContext(FilamentHost);
}

export function useStandaloneFilament() {
  return useFilamentCapabilities().product === "filament";
}
