import { useEffect, useMemo, useState } from "react";
import type { Address } from "./addresses";
import { load, type Screen } from "./requests";

/** What the Spoolman-compatible API section shows, read once on mount and kept as requests change it. */
export function useAddressesScreen() {
  const [addresses, setAddresses] = useState<Address[] | null>(null);
  const [hidden, setHidden] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const screen = useMemo<Screen>(() => ({ show: setAddresses, hide: () => setHidden(true), setError, setNotice }), []);

  useEffect(() => {
    void load(screen);
  }, [screen]);

  return { hidden, addresses, error, notice, setNotice, screen };
}
