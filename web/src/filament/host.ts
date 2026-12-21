import { createContext, useContext } from "react";
import { isIngress } from "../app-path";

type Capabilities = {
  product: "prism3d" | "filament";
  identity: "local" | "home-assistant";
  printers: boolean;
  climate: boolean;
  invoiceAi: boolean;
};

// The host installs the AI routes independently of whether it can keep credentials.
export const workshop: Capabilities = {
  product: "prism3d",
  identity: "local",
  printers: true,
  climate: true,
  invoiceAi: true,
};
export const selfHosted: Capabilities = { ...workshop, product: "filament", printers: false, climate: false };
export const homeAssistantApp: Capabilities = { ...selfHosted, identity: "home-assistant" };

/** The deployment selects the shell. An unavailable workshop API never changes the host. */
export function filamentHost() {
  if (isIngress()) return homeAssistantApp;
  return document.documentElement.dataset.filamentHost === "standalone" ? selfHosted : workshop;
}

export const FilamentHost = createContext(workshop);

export function useFilamentCapabilities() {
  return useContext(FilamentHost);
}

export function useStandaloneFilament() {
  return useFilamentCapabilities().product === "filament";
}

export function useHomeAssistantApp() {
  return useFilamentCapabilities().identity === "home-assistant";
}
