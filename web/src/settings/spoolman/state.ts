import { useEffect, useMemo, useState } from "react";
import { useFilamentSection } from "../availability";
import { type Address, unread } from "./addresses";
import { load, type Screen } from "./requests";

/** What the Spoolman-compatible API section shows, read once on mount and kept as requests change it. */
export function useAddressesScreen() {
  const [addresses, setAddresses] = useState<Address[] | null>(null);
  const { hidden, hide, error, setError } = useFilamentSection(unread);
  const [notice, setNotice] = useState<string | null>(null);

  const screen = useMemo<Screen>(() => ({ show: setAddresses, hide, setError, setNotice }), [hide, setError]);

  useEffect(() => {
    void load(screen);
  }, [screen]);

  return { hidden, addresses, error, notice, setNotice, screen };
}
