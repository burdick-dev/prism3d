import { createContext, useContext } from "react";

/** The deployment selects the shell. An unavailable workshop API never changes the host. */
export const StandaloneFilament = createContext(false);

export function useStandaloneFilament() {
  return useContext(StandaloneFilament);
}
