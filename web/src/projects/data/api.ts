import { loginPath } from "../../sign-in/flow";

const root = "/api/projects/discover";

export type Community = { domain: string; name: string };
export type SearchProviderInfo = { id: string; name: string; key_url: string; terms_url: string };
export type DiscoverSettings = {
  providers: SearchProviderInfo[];
  provider: string | null;
  has_api_key: boolean;
  credentials_available: boolean;
  communities: (Community & { custom: boolean })[];
};
export type SettingsUpdate = {
  provider: string | null;
  api_key?: string;
  custom_communities: Community[];
};
export type SearchScope = { query: string; domains: string[] };
export type SearchResult = { title: string; url: string; domain: string; snippet: string | null };

export async function getDiscoverSettings(signal: AbortSignal): Promise<DiscoverSettings> {
  const response = await request("/settings", { signal });
  return response.json();
}

export async function putDiscoverSettings(update: SettingsUpdate): Promise<void> {
  await expectNoContent("/settings", json("PUT", update));
}

export async function testDiscoverConnection(provider: string, api_key?: string): Promise<void> {
  await expectNoContent("/test", json("POST", { provider, api_key }));
}

export async function searchDiscover(scope: SearchScope): Promise<{ results: SearchResult[] }> {
  const response = await request("/search", json("POST", scope));
  return response.json();
}

function json(method: string, body: unknown): RequestInit {
  return { method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) };
}

async function expectNoContent(path: string, options: RequestInit) {
  const response = await request(path, options);
  if (response.status !== 204) throw new Error("Unexpected Discover response");
}

async function request(path: string, options: RequestInit): Promise<Response> {
  const response = await fetch(root + path, { credentials: "same-origin", ...options });
  if (response.status === 401) {
    window.location.assign(loginPath(window.location.pathname + window.location.search));
  }
  // Never display a provider or proxy error body, which could contain request data.
  if (!response.ok) throw new Error(`Discover request failed (${response.status})`);
  return response;
}
