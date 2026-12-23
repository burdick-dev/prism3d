import { useEffect, useState } from "react";
import { privateRequest } from "../../settings/connected-accounts/requests";
import type { FleetPrinter } from "./fleet-printer";
import type { PrusaFleet, PrusaPrinter } from "./use-prusa-fleet";

// One demand signal per visible account, never per card. The server checks
// local reachability, refresh deadlines and shared account leases before MCP.
function requests(fleet: FleetPrinter[], personal: PrusaPrinter[]) {
  const accounts = new Set<string>();
  const add = ({ account_id, revision }: PrusaPrinter) => {
    accounts.add(JSON.stringify({ account_id, revision }));
  };
  for (const printer of fleet) {
    if ("snapshot" in printer) add(printer.snapshot);
  }
  for (const printer of personal) {
    if (printer.local_id && printer.supplement_due === true) add(printer);
  }
  return [...accounts].sort().join("\n");
}

async function poll(body: string) {
  const response = await fetch("/api/printers/prusa-connect/poll", {
    ...privateRequest,
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body,
    // Once dispatched, allow token rotation to finish even if the view changes.
    signal: AbortSignal.timeout(90_000),
  });
  return response.status;
}

export function usePrusaPoll(fleet: FleetPrinter[], { visit, client, reload, printers }: PrusaFleet) {
  const demand = requests(fleet, printers);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    setFailed(false);
    if (!demand || visit === null) return;
    const controller = new AbortController();
    const { signal } = controller;
    let timer: ReturnType<typeof setTimeout>;
    async function check() {
      if (signal.aborted || document.hidden) return;
      const statuses = await Promise.all(demand.split("\n").map((body) => poll(body).catch(() => 0)));
      if (signal.aborted) return;
      if (statuses.some((status) => [401, 403, 409].includes(status))) {
        await client.resetQueries({ queryKey: ["prusa-connect", visit], type: "active" });
        return;
      }
      setFailed(statuses.some((status) => status !== 204));
      await reload({ cancelRefetch: false });
      if (!signal.aborted) timer = setTimeout(check, 10_000);
    }
    timer = setTimeout(check, 1000);
    return () => {
      controller.abort();
      clearTimeout(timer);
    };
  }, [client, demand, reload, visit]);
  return !!demand && failed;
}
