import { loginPath } from "../../sign-in/flow";
import { discoveryPreview, webUrl } from "./web-url";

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
export type SearchScope = { provider: string; query: string; domains: string[]; page?: number };
export type SearchResult = {
  title: string;
  url: string;
  listing_profile_id?: string;
  domain: string;
  engine_count?: number;
  snippet: string | null;
  thumbnail_url?: string | undefined;
  details?: string;
  images?: string[];
};
type SearchPage = {
  results: SearchResult[];
  next_page: number | null;
  partial: boolean;
  searxng_revision?: string;
  searxng_engines?: string[] | undefined;
  failed_engines?: string[];
};
export type SearxngSearchIssue = "searxng_engines_required" | "searxng_engines_missing" | "searxng_engines_changed";
type SearchReply =
  | ({ kind: "results" } & SearchPage)
  | { kind: "scope_too_long" | "search_provider_setup_required" | SearxngSearchIssue };
export type SearxngEngines = { available: string[] | null; selected: string[] };
type SearxngTestResult = { partial: boolean; failed_engines: string[] };

/** A listing anchor identifies a link, not the contents of the selected file. */
export function listingTitle({ title, listing_profile_id }: SearchResult) {
  return listing_profile_id ? `${title} · Profile ${listing_profile_id}` : title;
}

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

export async function testDiscoverConnection(
  provider: string,
  api_key?: string,
): Promise<"verified" | "conflict" | "rate-limited"> {
  const response = await request("/test", json("POST", { provider, api_key }));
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

export async function searchDiscover(scope: SearchScope, revision?: string): Promise<SearchReply> {
  const builtin = scope.provider === "searxng";
  const body = builtin ? { ...scope, searxng_revision: revision } : scope;
  const response = await request("/search", json("POST", body));
  const issue = await searchIssue(response, builtin);
  if (issue) return { kind: issue };
  requireSuccess(response);
  const page: SearchPage = await response.json();
  return {
    kind: "results",
    next_page: page.next_page,
    partial: page.partial,
    ...(builtin ? engineDetails(page) : {}),
    results: page.results.filter(({ url }) => webUrl(url)).map(withSafePreviews),
  };
}

function engineDetails({ searxng_revision, searxng_engines, failed_engines }: SearchPage) {
  return {
    ...(typeof searxng_revision === "string" ? { searxng_revision } : {}),
    ...(Array.isArray(searxng_engines) ? { searxng_engines } : {}),
    ...(Array.isArray(failed_engines) ? { failed_engines } : {}),
  };
}

async function searchIssue(response: Response, builtin: boolean) {
  const { status } = response;
  if (status !== 422 && status !== 409) return;
  const error: { code?: unknown } | null = await response.json().catch(() => null);
  return knownSearchIssue(status, builtin, error?.code);
}

function knownSearchIssue(status: number, builtin: boolean, code: unknown) {
  if (status === 422 && code === "scope_too_long") return code;
  if (!builtin && code === "search_provider_setup_required") return code;
  if (builtin && status === 409 && isSearxngSearchIssue(code)) return code;
  return undefined;
}

export function isSearxngSearchIssue(code: unknown): code is SearxngSearchIssue {
  return (
    code === "searxng_engines_required" || code === "searxng_engines_missing" || code === "searxng_engines_changed"
  );
}

function withSafePreviews(item: SearchResult): SearchResult {
  const previews = [item.thumbnail_url, ...(item.images ?? [])].map(discoveryPreview);
  const images = [...new Set(previews.filter((src) => src !== undefined))];
  return { ...item, thumbnail_url: images[0], images };
}

function json(method: string, body: unknown): RequestInit {
  return { method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) };
}

function requireSuccess(response: Response) {
  // Never display a provider or proxy error body, which could contain request data.
  if (!response.ok) throw new Error(`Discover request failed (${response.status})`);
}

async function request(path: string, options: RequestInit, optional = false): Promise<Response> {
  const response = await fetch(root + path, { credentials: "same-origin", ...options });
  if (response.status === 401) {
    // Reading optional Library settings must not force an anonymous
    // visitor out of an otherwise open workshop's Settings page.
    if (optional) throw new ProjectsUnavailable("Sign in to use the Library.");
    window.location.assign(loginPath(window.location.pathname + window.location.search));
  }
  return response;
}
