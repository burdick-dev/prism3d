import { appPath, appRequest, isIngress, reportIngressDenial } from "./app-path";
import { loginPath } from "./sign-in/flow";

export type Result<T> =
  | { ok: true; data: T }
  | { ok: false; error: string; status?: number; code?: string | undefined };

type RequestOptions = {
  method?: string;
  body?: unknown;
  signal?: AbortSignal | undefined;
  redact?: string | undefined;
  signIn?: boolean;
};

export async function settingsRequest(path: string, options: RequestInit) {
  const response = await appRequest(path, options);
  reportIngressDenial(response);
  return response;
}

export function signInToSettings() {
  if (isIngress()) return;
  const { search, hash } = window.location;
  const next = appPath() === "/settings" ? `/settings${search}${hash}` : "/settings";
  window.location.assign(loginPath(next));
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
  if (signIn && response.status === 401) {
    signInToSettings();
    return { ok: false, error: "Sign in again to continue." };
  }
  if (!response.ok) return refusal(response, fallback, redact);
  if (expectedStatus !== undefined && response.status !== expectedStatus) return { ok: false, error: fallback };
  return { ok: true, data: await decode(response) };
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
