import { useEffect, useMemo, useState } from "react";
import { type NewInvite, type People, type ShownCode, stillOpen, without } from "./people";
import { load, type Screen } from "./requests";

/** What the people section shows, read once on mount and kept as requests change it. */
export function usePeopleScreen() {
  const [list, setList] = useState<People | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [created, setCreated] = useState<NewInvite | null>(null);
  const [code, setCode] = useState<ShownCode | null>(null);

  const screen = useMemo<Screen>(
    () => ({
      show: (body) => {
        setList(body);
        setCreated((shown) => stillOpen(shown, body));
      },
      setError,
      setNotice,
      setCreated,
      setCode,
      forget: (id) => {
        setList((shown) => shown && without(shown, id));
        setCreated((shown) => (shown?.id === id ? null : shown));
        setCode((shown) => (shown?.for === id ? null : shown));
      },
    }),
    [],
  );

  useEffect(() => {
    void load(screen);
  }, [screen]);

  return { list, error, notice, setNotice, created, code, screen };
}

/** Runs one write at a time; the controls that start one are disabled while it runs. */
export function useWrite(clearNotice: () => void) {
  const [busy, setBusy] = useState(false);
  async function write<T>(work: () => Promise<T>): Promise<T | undefined> {
    if (busy) return undefined;
    setBusy(true);
    clearNotice();
    try {
      return await work();
    } finally {
      setBusy(false);
    }
  }
  return { busy, write };
}
