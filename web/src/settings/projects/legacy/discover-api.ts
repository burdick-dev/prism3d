import { loginPath } from "../../../sign-in/flow";

const root = "/api/projects/discover";

export type Community = { domain: string; name: string };
export type SearchProviderInfo = {
  id: string;
  name: string;
  key_url: string | null;
  terms_url: string | null;
  has_api_key: boolean;
  key_needs_replacement: boolean;
  key_refused?: boolean;
  connection_revision: string;
  checked_at: number | null;
  connection_error: string | null;
};
export type DiscoverSettings = {
  providers: SearchProviderInfo[];
  default_provider?: string | null;
  credentials_available: boolean;
  communities: (Community & { custom: boolean })[];
};
export type SettingsAction =
  | { action: "save_provider"; provider: string; api_key: string }
  | { action: "remove_provider"; provider: string; connection_revision: string }
  | { action: "set_default_provider"; default_provider: string | null }
  | { action: "add_community"; community: Community }
  | { action: "remove_community"; domain: string };
export type SearxngEngines = { available: string[] | null; selected: string[] };
type SearxngTestResult = { partial: boolean; failed_engines: string[] };

const unavailableProjectsStatuses = new Set([403, 404, 502, 503]);

export class ProjectsUnavailable extends Error {}

export async function getDiscoverSettings(signal: AbortSignal, optional = false): Promise<DiscoverSettings> {
  const response = await request("/settings", { signal }, optional);
  if (unavailableProjectsStatuses.has(response.status)) {
    throw new ProjectsUnavailable("Discover settings are unavailable");
  }
  requireSuccess(response);
  return response.json();
}

export async function putDiscoverSettings(
  update: SettingsAction,
): Promise<"saved" | "invalid" | "conflict" | "rate-limited"> {
  const response = await request("/settings", json("PUT", update));
  switch (response.status) {
    case 204:
      return "saved";
    case 409:
      return "conflict";
    case 422:
      return "invalid";
    case 429:
      return "rate-limited";
    default:
      throw new Error("Unexpected Discover settings response");
  }
}

export async function getSearxngEngines(signal: AbortSignal): Promise<SearxngEngines | null> {
  const response = await request("/searxng", { signal }, true);
  if (response.status === 404) return null;
  requireSuccess(response);
  return response.json();
}

export async function putSearxngEngines(engines: string[]) {
  requireSuccess(await request("/searxng", json("PUT", { engines }), true));
}

export async function testDiscoverConnection(provider: string): Promise<"verified" | "conflict" | "rate-limited"> {
  const response = await request("/test", json("POST", { provider }));
  if (response.status === 409) return "conflict";
  if (response.status === 429) return "rate-limited";
  if (response.status === 204) return "verified";
  throw new Error("Unexpected Discover connection test response");
}

export async function testSearxngConnection(): Promise<SearxngTestResult | "rate-limited"> {
  const response = await request("/test", json("POST", { provider: "searxng" }));
  if (response.status === 429) return "rate-limited";
  if (response.status === 204) return { partial: false, failed_engines: [] };
  requireSuccess(response);
  const result: SearxngTestResult = await response.json();
  if (typeof result.partial !== "boolean" || !Array.isArray(result.failed_engines)) {
    throw new Error("Unexpected SearXNG connection test response");
  }
  return result;
}

export function json(method: string, body: unknown): RequestInit {
  return { method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) };
}

export function requireSuccess(response: Response) {
  // Never display a provider or proxy error body, which could contain request data.
  if (!response.ok) throw new Error(`Discover request failed (${response.status})`);
}

export async function request(path: string, options: RequestInit, optional = false): Promise<Response> {
  const response = await fetch(root + path, { credentials: "same-origin", ...options });
  if (response.status === 401) {
    // Reading optional Library settings must not force an anonymous
    // visitor out of an otherwise open workshop's Settings page.
    if (optional) throw new ProjectsUnavailable("Sign in to use the Library.");
    window.location.assign(loginPath(window.location.pathname + window.location.search));
  }
  return response;
}
