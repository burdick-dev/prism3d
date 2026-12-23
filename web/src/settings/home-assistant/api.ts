import { type Result, requestEmpty, requestJson } from "../../profile-request";
import type { SavedConnectionStatus } from "../saved-connection";
import type { Discovery } from "./sensors";

export { type Result, requestEmpty, requestJson } from "../../profile-request";

const path = "/api/settings/home-assistant";

type MonitorStatus = SavedConnectionStatus & { state: Exclude<SavedConnectionStatus["state"], "unchecked"> };

export type Connection =
  | { url: null; token_saved: false; revision?: never; status?: null }
  | { url: string; token_saved: true; revision: string; status?: MonitorStatus | null };
export type ConnectionInput = { url: string; token?: string };
export function isConnectionChanged(result: Result<unknown>) {
  return !result.ok && result.status === 409 && result.code === "home_assistant_connection_changed";
}

export function readConnection(signal?: AbortSignal) {
  return requestJson<Connection>(path, "Could not read the Home Assistant settings.", { signal });
}

export function readStatus(signal: AbortSignal) {
  return requestJson<MonitorStatus>(`${path}/status`, "Could not read Home Assistant status.", { signal });
}

export function testConnection(body: ConnectionInput) {
  return requestEmpty(`${path}/test`, "Could not test the Home Assistant connection.", {
    method: "POST",
    body,
    redact: body.token,
  });
}

export function saveConnection(body: ConnectionInput) {
  return requestJson<Connection>(path, "Could not save the Home Assistant connection.", {
    method: "PUT",
    body,
    redact: body.token,
  });
}

export function removeConnection(revision: string) {
  const query = new URLSearchParams({ revision });
  return requestEmpty(`${path}?${query}`, "Could not remove the Home Assistant connection.", { method: "DELETE" });
}

export function readDevices(signal: AbortSignal) {
  return requestJson<Discovery>(`${path}/devices`, "Could not read devices from Home Assistant.", { signal });
}
