import { useEffect, useMemo, useState } from "react";
import type { Client, Registered } from "./clients";
import { load, type Screen } from "./requests";

/** What the API clients section shows, read once on mount and kept as requests change it. */
export function useClientsScreen() {
  const [clients, setClients] = useState<Client[] | null>(null);
  const [closed, setClosed] = useState(false);
  const [hidden, setHidden] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [registered, setRegistered] = useState<Registered | null>(null);

  const screen = useMemo<Screen>(
    () => ({
      show: (list) => {
        setClients(list);
        setClosed(false);
        // A secret on screen goes with its client.
        setRegistered((shown) => (shown && list.some((client) => client.id === shown.id) ? shown : null));
      },
      close: () => {
        setClosed(true);
        setClients(null);
        setRegistered(null);
      },
      hide: () => setHidden(true),
      setError,
      setNotice,
      setRegistered,
    }),
    [],
  );

  useEffect(() => {
    void load(screen);
  }, [screen]);

  return { hidden, clients, closed, error, notice, setNotice, registered, setRegistered, screen };
}
