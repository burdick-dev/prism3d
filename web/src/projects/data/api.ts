import { loginPath } from "../../sign-in/flow";
import { discoveryPreview, webUrl } from "./web-url";

const root = "/api/projects/discover";

export type Community = { domain: string; name: string };
export type SearchProviderInfo = { id: string; name: string; key_url: string; terms_url: string };
export type DiscoverConnectionStatus = {
  state: "connected" | "not_connected" | "checking";
  checked_at?: string;
  reason?: string;
};
export type DiscoverSettings = {
  providers: SearchProviderInfo[];
  provider: string | null;
  provider_revision: string;
  has_api_key: boolean;
  key_needs_replacement: boolean;
  credentials_available: boolean;
  status?: DiscoverConnectionStatus;
  communities: (Community & { custom: boolean })[];
};
export type SettingsAction =
  | { action: "save_provider"; provider: string; api_key: string }
  | { action: "remove_provider"; provider_revision: string }
  | { action: "add_community"; community: Community }
  | { action: "remove_community"; domain: string };
export type SearchScope = { query: string; domains: string[] };
export type SearchResult = {
  title: string;
  url: string;
  listing_profile_id?: string;
  domain: string;
  snippet: string | null;
  thumbnail_url?: string;
};
type SearchReply = { kind: "results"; results: SearchResult[] } | { kind: "scope_too_long" };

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

export async function putDiscoverSettings(update: SettingsAction): Promise<"saved" | "invalid" | "conflict"> {
  const response = await request("/settings", json("PUT", update));
  switch (response.status) {
    case 204:
      return "saved";
    case 409:
      return "conflict";
    case 422:
      return "invalid";
    default:
      throw new Error("Unexpected Discover settings response");
  }
}

export async function testDiscoverConnection(provider: string) {
  const response = await request("/test", json("POST", { provider }));
  if (response.status === 429) return "rate-limited";
  if (response.status === 204) return "passed";
  return "failed";
}

export async function searchDiscover(scope: SearchScope): Promise<SearchReply> {
  const response = await request("/search", json("POST", scope));
  if (response.status === 422) {
    const error: { code?: unknown } | null = await response.json().catch(() => null);
    if (error?.code === "scope_too_long") return { kind: "scope_too_long" };
  }
  requireSuccess(response);
  const { results }: { results: SearchResult[] } = await response.json();
  const listings = results.filter(({ url }) => webUrl(url));
  return {
    kind: "results",
    results: listings.map((item) => ({ ...item, thumbnail_url: discoveryPreview(item.thumbnail_url) })),
  };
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
