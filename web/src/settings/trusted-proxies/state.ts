import { useEffect, useMemo, useState } from "react";
import { load, type Screen } from "../address-list/requests";
import { type Proxies, proxies } from "./proxies";

/** What the Trusted proxies section shows, read once on mount and kept as requests change it. */
export function useProxiesScreen() {
  const [read, setRead] = useState<Proxies | null>(null);
  const [hidden, setHidden] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const screen = useMemo<Screen<Proxies>>(
    () => ({ show: setRead, hide: () => setHidden(true), setError, setNotice }),
    [],
  );

  useEffect(() => {
    void load(proxies, screen);
  }, [screen]);

  return { hidden, read, error, notice, setNotice, screen };
}
