import type { Mutation, RequestContext, Resource } from "@prism3d/shared/runtime";
import { number, record, text } from "./wire";

const owner = { id: "printers" };
const path = "prusa-connect";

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
  observed_at?: string | null;
  stale?: boolean;
  supplement_due?: boolean;
  telemetry?: Telemetry | null;
  can_manage_camera?: boolean;
  camera?: { kind: "rtsp"; shown: string; id: string } | null;
  cloud_snapshots?: boolean;
};

const uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i;
const uuidValue = (value: unknown) => text(value) && uuid.test(value);
const isDate = (value: unknown) => text(value) && Number.isFinite(Date.parse(value));

function validCamera({ camera, id, can_manage_camera }: Record<string, unknown>) {
  return (
    camera == null ||
    (record(camera) &&
      can_manage_camera === true &&
      camera["kind"] === "rtsp" &&
      text(camera["shown"]) &&
      uuidValue(camera["id"]) &&
      uuidValue(id))
  );
}

function validLink({ local_id, local_revision }: Record<string, unknown>) {
  return (local_id === undefined && local_revision === undefined) || (uuidValue(local_id) && uuidValue(local_revision));
}

function isTelemetry(value: unknown) {
  if (value == null) return true;
  if (!record(value)) return false;
  const { firmware, estimated_end, ...numbers } = value;
  return (
    [firmware, estimated_end].every((item) => item == null || text(item)) &&
    Object.values(numbers).every((item) => item == null || number(item))
  );
}

function validSnapshot(value: unknown): value is PrusaPrinter {
  if (!record(value)) return false;
  const { id, account_id, revision, name, connection, online, checked_at, location, model, state, telemetry } = value;
  return (
    [id, account_id, revision, name, connection].every((item) => text(item) && item.trim() !== "") &&
    (checked_at === null ? !!value["local_id"] : isDate(checked_at)) &&
    (online === null || typeof online === "boolean") &&
    [location, model, state].every((item) => item === null || text(item)) &&
    isTelemetry(telemetry) &&
    validCamera(value) &&
    validLink(value)
  );
}

export const prusaFleetResource: Resource<PrusaPrinter[] | null> = {
  owner,
  key: [path],
  staleTime: 0,
  async read({ session, request }) {
    if (session.access.role === "guest") return null;
    const response = await request(path, { redirect: "error" });
    if (response.status === 401 || response.status === 404) return null;
    if (response.status !== 200) throw new Error("Prusa Connect list unavailable");
    const body: unknown = await response.json();
    const printers = record(body) ? body["printers"] : undefined;
    if (!Array.isArray(printers) || !printers.every(validSnapshot)) throw new Error("Invalid Prusa Connect list");
    return printers;
  },
};

export type PrusaEdit = {
  name: string;
  location: string | null;
  buddy_camera?: string | null | undefined;
  cloud_snapshots?: boolean | undefined;
};
export type PrusaTarget = Pick<PrusaPrinter, "id" | "account_id" | "revision">;
type Action = "refresh" | "remove" | "snapshot" | PrusaEdit;
type PrusaAction = { target: PrusaTarget; action: Action };

export function postPrusaAction({ target, action }: PrusaAction, { request }: RequestContext, signal?: AbortSignal) {
  const { id, account_id, revision } = target;
  const editing = typeof action !== "string";
  return request(`${path}/${editing ? "edit" : action}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    redirect: "error",
    body: JSON.stringify(editing ? { id, account_id, revision, ...action } : { id, account_id, revision }),
    ...(signal ? { signal } : {}),
  });
}

export const prusaAction: Mutation<PrusaAction, number> = {
  owner,
  record: ({ target }) => ["prusa-printer", target.id],
  async write(input, context) {
    return (await postPrusaAction(input, context)).status;
  },
  effects(_, { action }, cache) {
    if (action !== "snapshot") cache.invalidate(prusaFleetResource.key);
  },
};
