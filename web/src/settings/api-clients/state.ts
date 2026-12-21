import { useEffect, useMemo, useState } from "react";
import { useFilamentSection } from "../availability";
import { type Client, type Registered, unread } from "./clients";
import { load, type Screen } from "./requests";

/** What the API clients section shows, read once on mount and kept as requests change it. */
export function useClientsScreen() {
  const [clients, setClients] = useState<Client[] | null>(null);
  const [closed, setClosed] = useState(false);
  const { hidden, hide, error, setError } = useFilamentSection(unread);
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
      hide,
      setError,
      setNotice,
      setRegistered,
    }),
    [hide, setError],
  );

  useEffect(() => {
    void load(screen);
  }, [screen]);

  return { hidden, clients, closed, error, notice, setNotice, registered, setRegistered, screen };
}
