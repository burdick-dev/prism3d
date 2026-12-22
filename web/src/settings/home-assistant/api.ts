import { settingsRequest, signInToSettings } from "../paths";
import type { SavedConnectionStatus } from "../saved-connection";
import type { Discovery } from "./sensors";

const path = "/api/settings/home-assistant";

type MonitorStatus = SavedConnectionStatus & { state: Exclude<SavedConnectionStatus["state"], "unchecked"> };

export type Connection =
  | { url: null; token_saved: false; revision?: never; status?: null }
  | { url: string; token_saved: true; revision: string; status?: MonitorStatus | null };
export type ConnectionInput = { url: string; token?: string };
export type Result<T> =
  | { ok: true; data: T }
  | { ok: false; error: string; status?: number; code?: string | undefined };
type RequestOptions = {
  method?: string;
  body?: unknown;
  signal?: AbortSignal | undefined;
  redact?: string | undefined;
  /** False answers a 401 as a refusal, for a card a profile-less visitor may not use, instead of sending Settings to sign-in. */
  signIn?: boolean;
};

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

export function requestJson<T>(url: string, fallback: string, options: RequestOptions) {
  return request(url, fallback, (response) => response.json() as Promise<T>, options);
}

export function requestEmpty(url: string, fallback: string, options: RequestOptions) {
  return request(url, fallback, () => null, options, 204);
}

async function request<T>(
  url: string,
  fallback: string,
  decode: (response: Response) => T | Promise<T>,
  options: RequestOptions,
  expectedStatus?: number,
): Promise<Result<T>> {
  try {
    return await answered(await send(url, options), fallback, decode, options, expectedStatus);
  } catch {
    return { ok: false, error: fallback };
  }
}

function send(url: string, { method = "GET", body, signal }: RequestOptions) {
  const json: Record<string, string> = body === undefined ? {} : { "Content-Type": "application/json" };
  return settingsRequest(url, {
    method,
    credentials: "same-origin",
    headers: { Accept: "application/json", ...json },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    ...(signal === undefined ? {} : { signal }),
  });
}

async function answered<T>(
  response: Response,
  fallback: string,
  decode: (response: Response) => T | Promise<T>,
  { redact, signIn = true }: RequestOptions,
  expectedStatus?: number,
): Promise<Result<T>> {
  if (signIn && response.status === 401) return signedOut();
  if (!response.ok) return refusal(response, fallback, redact);
  if (expectedStatus !== undefined && response.status !== expectedStatus) return { ok: false, error: fallback };
  return { ok: true, data: await decode(response) };
}

function signedOut(): Result<never> {
  signInToSettings();
  return { ok: false, error: "Sign in again to continue." };
}

async function refusal(response: Response, fallback: string, token?: string): Promise<Result<never>> {
  const payload = (await response.json().catch(() => null)) as { error?: unknown; code?: unknown } | null;
  const error = (typeof payload?.error === "string" && payload.error.trim()) || fallback;
  return {
    ok: false,
    status: response.status,
    code: typeof payload?.code === "string" ? payload.code : undefined,
    error: token ? error.replaceAll(token, "[redacted]") : error,
  };
}
