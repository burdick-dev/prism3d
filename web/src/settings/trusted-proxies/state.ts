import { useEffect, useMemo, useState } from "react";
import { load, type Screen } from "../address-list/requests";
import { useFilamentSection } from "../availability";
import { type Proxies, proxies, unread } from "./proxies";

/** What the Trusted proxies section shows, read once on mount and kept as requests change it. */
export function useProxiesScreen() {
  const [read, setRead] = useState<Proxies | null>(null);
  const { hidden, hide, error, setError } = useFilamentSection(unread);
  const [notice, setNotice] = useState<string | null>(null);

  const screen = useMemo<Screen<Proxies>>(() => ({ show: setRead, hide, setError, setNotice }), [hide, setError]);

  useEffect(() => {
    void load(proxies, screen);
  }, [screen]);

  return { hidden, read, error, notice, setNotice, screen };
}
