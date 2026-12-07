import { useCallback, useEffect, useRef, useState } from "react";
import { loginPath } from "../../sign-in/flow";
import type { Printer } from "./printers";
import { notices } from "./requests";

/**
 * The printer list, read now and every two seconds. `reload` reads it again at once, after a
 * change. Each read is numbered, so a slow, older response cannot replace a newer list.
 */
export function usePrinters(every = 2000) {
  const [printers, setPrinters] = useState<Printer[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const latest = useRef(0);

  const reload = useCallback(async () => {
    const ticket = ++latest.current;
    try {
      const response = await fetch("/api/printers", { credentials: "same-origin" });
      if (ticket !== latest.current) return;
      if (response.status === 401) {
        window.location.assign(loginPath("/"));
        return;
      }
      if (!response.ok) {
        setError(notices.unread);
        return;
      }
      const body = (await response.json()) as Printer[];
      if (ticket !== latest.current) return;
      setPrinters(body);
      setError(null);
    } catch {
      if (ticket === latest.current) setError(notices.unread);
    }
  }, []);

  useEffect(() => {
    void reload();
    const timer = window.setInterval(() => void reload(), every);
    return () => window.clearInterval(timer);
  }, [reload, every]);

  return { printers, error, reload };
}
