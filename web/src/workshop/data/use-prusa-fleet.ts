import { QueryClient, useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useAccess } from "../../access";
import { privateRequest } from "../../settings/connected-accounts/requests";
import { useAccountVisit } from "../../settings/connected-accounts/use-account-visit";

const path = "/api/printers/prusa-connect";

export type PrusaPrinter = {
  id: string;
  account_id: string;
  revision: string;
  name: string;
  location: string | null;
  model: string | null;
  connection: string;
  state: string | null;
  online: boolean | null;
  checked_at: string;
};

function validPrinter(printer: PrusaPrinter) {
  const { id, account_id, revision, name, connection, checked_at, online } = printer;
  if (![id, account_id, revision, name, connection].every((field) => typeof field === "string" && field.trim())) {
    return false;
  }
  if (typeof checked_at !== "string" || !Number.isFinite(Date.parse(checked_at))) return false;
  if (online !== null && typeof online !== "boolean") return false;
  return [printer.location, printer.model, printer.state].every((field) => field === null || typeof field === "string");
}

async function readFleet(signal: AbortSignal): Promise<PrusaPrinter[] | null> {
  const response = await fetch(path, {
    ...privateRequest,
    signal: AbortSignal.any([signal, AbortSignal.timeout(10_000)]),
  });
  if (response.status === 401 || response.status === 404) return null;
  if (response.status !== 200) throw new Error("Prusa Connect list unavailable");
  const { printers } = await response.json();
  if (!Array.isArray(printers) || !printers.every(validPrinter)) throw new Error("Invalid Prusa Connect list");
  return printers;
}

export function usePrusaFleet() {
  const guest = useAccess().role === "guest";
  // Never put private bindings into the shared workshop cache or event stream.
  const [client] = useState(() => new QueryClient());
  const visit = useAccountVisit();
  const queryKey = ["prusa-connect", visit];
  const query = useQuery(
    {
      queryKey,
      queryFn: ({ signal }) => readFleet(signal),
      enabled: !guest && visit !== null,
      gcTime: 0,
      retry: false,
      networkMode: "always",
      // Only recheck the local list and authorization. Prusa is contacted by an explicit POST.
      refetchInterval: ({ state }) => (state.data === null ? false : 10_000),
    },
    client,
  );
  return {
    printers: query.isSuccess ? (query.data ?? []) : [],
    loading: !guest && query.isPending,
    retry: query.isError ? () => void query.refetch() : undefined,
    client,
    queryKey,
  };
}

export type PrusaFleet = ReturnType<typeof usePrusaFleet>;
type Action = "refresh" | "remove";

async function change({ id, account_id, revision }: PrusaPrinter, action: Action) {
  const response = await fetch(`${path}/${action}`, {
    ...privateRequest,
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ id, account_id, revision }),
    signal: AbortSignal.timeout(30_000),
  });
  return response.status;
}

export function usePrusaAction(printer: PrusaPrinter, fleet: PrusaFleet) {
  const mutation = useMutation(
    {
      gcTime: 0,
      networkMode: "always",
      mutationFn: (action: Action) => change(printer, action),
      onSettled: (status) => {
        // A late write must not re-open a hidden tab's query or affect another visit.
        const current = { queryKey: fleet.queryKey, type: "active" } as const;
        if (status && [401, 403, 404, 409, 412].includes(status)) return fleet.client.resetQueries(current);
        return fleet.client.refetchQueries(current);
      },
    },
    fleet.client,
  );
  const failed = mutation.isError || (mutation.isSuccess && mutation.data !== 204);
  const notice = failed ? `Could not ${mutation.variables} this printer. Try again later.` : null;
  return { busy: mutation.isPending, run: mutation.mutate, reset: mutation.reset, notice };
}
