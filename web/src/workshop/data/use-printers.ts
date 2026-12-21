import { useQuery } from "@tanstack/react-query";
import { useCallback } from "react";
import { loginPath } from "../../sign-in/flow";
import { readCurrent } from "./changes";
import type { Printer } from "./printers";
import { keys, pollEvery, refresh, workshopClient } from "./query";
import { notices } from "./requests";

/** A read that found you signed out; the sign-in page is on its way. */
class SignedOut extends Error {}

async function readPrinters(signal: AbortSignal): Promise<Printer[]> {
  const response = await fetch("/api/printers", { credentials: "same-origin", cache: "no-store", signal });
  if (response.status === 401) {
    window.location.assign(loginPath("/"));
    throw new SignedOut();
  }
  if (!response.ok) throw new Error(notices.unread);
  return (await response.json()) as Printer[];
}

/**
 * The printer list. The change stream keeps it current; while the stream is down it is read again
 * every `every` milliseconds. `reload` reads it again at once, after a change. A read that is
 * stopped for a newer one never replaces it.
 */
export function usePrinters(every = 2000) {
  const query = useQuery(
    {
      queryKey: keys.printers,
      queryFn: ({ signal }) => readCurrent(() => readPrinters(signal)),
      refetchInterval: pollEvery(every),
    },
    workshopClient,
  );
  const reload = useCallback(() => refresh(keys.printers), []);
  const failed = query.isError && !(query.error instanceof SignedOut);
  return { printers: query.data ?? null, error: failed ? notices.unread : null, reload };
}
