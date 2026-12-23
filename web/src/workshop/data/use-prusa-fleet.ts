import { QueryClient, useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useAccess } from "../../access";
import { privateRequest } from "../../settings/connected-accounts/requests";
import { useAccountVisit } from "../../settings/connected-accounts/use-account-visit";

const path = "/api/printers/prusa-connect";

type Telemetry = {
  firmware?: string | null;
  nozzle_diameter_mm?: number | null;
  progress_percent?: number | null;
  time_remaining_seconds?: number | null;
  estimated_end?: string | null;
  nozzle_temperature_c?: number | null;
  nozzle_target_temperature_c?: number | null;
  bed_temperature_c?: number | null;
  bed_target_temperature_c?: number | null;
};

export type PrusaPrinter = {
  id: string;
  account_id: string;
  revision: string;
  local_id?: string;
  local_revision?: string | undefined;
  can_add_local?: boolean;
  name: string;
  location: string | null;
  model: string | null;
  connection: string;
  state: string | null;
  online: boolean | null;
  checked_at: string | null;
  /** Conservative lower bound on observation, distinct from the completed sync. */
  observed_at?: string | null;
  stale?: boolean;
  supplement_due?: boolean;
  telemetry?: Telemetry | null;
  can_manage_camera?: boolean;
  camera?: { kind: "rtsp"; shown: string; id: string } | null;
  cloud_snapshots?: boolean;
};

const uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i;

function validCamera({ camera, id, can_manage_camera }: PrusaPrinter) {
  if (camera == null) return true;
  return (
    can_manage_camera === true &&
    camera.kind === "rtsp" &&
    typeof camera.shown === "string" &&
    typeof camera.id === "string" &&
    uuid.test(camera.id) &&
    uuid.test(id)
  );
}

function validLink({ local_id, local_revision }: PrusaPrinter) {
  if (local_id === undefined && local_revision === undefined) return true;
  return (
    typeof local_id === "string" &&
    uuid.test(local_id) &&
    typeof local_revision === "string" &&
    uuid.test(local_revision)
  );
}

function validCheck({ checked_at, local_id }: PrusaPrinter) {
  if (checked_at === null) return !!local_id;
  return typeof checked_at === "string" && Number.isFinite(Date.parse(checked_at));
}

function validSnapshot(printer: PrusaPrinter) {
  const { id, account_id, revision, name, connection, online } = printer;
  if (![id, account_id, revision, name, connection].every((field) => typeof field === "string" && field.trim())) {
    return false;
  }
  if (!validCheck(printer)) return false;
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
  if (
    !Array.isArray(printers) ||
    !printers.every((printer) => validSnapshot(printer) && validCamera(printer) && validLink(printer))
  ) {
    throw new Error("Invalid Prusa Connect list");
  }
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
      // This GET only rechecks local data and authorization. Provider reads use a separate POST.
      refetchInterval: ({ state }) => (state.data === null ? false : 10_000),
    },
    client,
  );
  const authorized = !guest && query.isSuccess ? query.data : null;
  return {
    printers: authorized ?? [],
    loading: !guest && query.isPending,
    signedIn: authorized !== null,
    visit,
    reload: query.refetch,
    retry: query.isError ? () => void query.refetch() : undefined,
    client,
    queryKey,
  };
}

export type PrusaFleet = ReturnType<typeof usePrusaFleet>;
export type PrusaEdit = {
  name: string;
  location: string | null;
  buddy_camera?: string | null | undefined;
  cloud_snapshots?: boolean | undefined;
};
type Action = "refresh" | "remove" | PrusaEdit;
export type PrusaTarget = Pick<PrusaPrinter, "id" | "account_id" | "revision">;

export function sameBinding(a: PrusaTarget, b: PrusaTarget) {
  return a.id === b.id && a.account_id === b.account_id && a.revision === b.revision;
}

export function postPrusaPrinter(
  { id, account_id, revision }: PrusaTarget,
  action: Action | "snapshot",
  signal?: AbortSignal,
) {
  const target = { id, account_id, revision };
  const editing = typeof action !== "string";
  const timeout = AbortSignal.timeout(30_000);
  return fetch(`${path}/${editing ? "edit" : action}`, {
    ...privateRequest,
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(editing ? { ...target, ...action } : target),
    signal: signal ? AbortSignal.any([signal, timeout]) : timeout,
  });
}

export function usePrusaAction(printer: PrusaPrinter, fleet: PrusaFleet) {
  const mutation = useMutation(
    {
      gcTime: 0,
      networkMode: "always",
      mutationFn: async (action: Action) => (await postPrusaPrinter(printer, action)).status,
      onSettled: (status, _, action) => {
        // A late write must not re-open a hidden tab's query or affect another visit.
        const current = { queryKey: fleet.queryKey, type: "active" } as const;
        if (status && [401, 403, 404, 409, 412].includes(status)) return fleet.client.resetQueries(current);
        // Discard the photo immediately, even if the list takes a while to reload.
        if (status === 204 && typeof action !== "string" && action.cloud_snapshots === false) {
          fleet.client.setQueriesData<PrusaPrinter[] | null>(current, (rows) =>
            rows?.map((row) => (sameBinding(row, printer) ? { ...row, cloud_snapshots: false } : row)),
          );
        }
        return fleet.client.refetchQueries(current);
      },
    },
    fleet.client,
  );
  const failed = mutation.isError || (mutation.isSuccess && mutation.data !== 204);
  const verb = typeof mutation.variables === "string" ? mutation.variables : "edit";
  const notice = failed ? `Could not ${verb} this printer. Try again later.` : null;
  const code = failed ? `${verb}_failed` : undefined;
  return { busy: mutation.isPending, run: mutation.mutate, reset: mutation.reset, notice, code };
}
