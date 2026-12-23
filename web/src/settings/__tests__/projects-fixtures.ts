import type { DiscoverSettings, SearchProviderInfo } from "../projects/legacy/discover-api";

// Wire replies for the legacy React Settings tests, independent of the old Projects screen.
export const settingsPath = "/api/projects/discover/settings";
export const searchPath = "/api/projects/discover/search";
export const enginesPath = "/api/projects/discover/searxng";
export const testPath = "/api/projects/discover/test";
export const storageSettingsPath = "/api/projects/storage/settings";

function provider(id: string, name: string): SearchProviderInfo {
  return {
    id,
    name,
    key_url: null,
    terms_url: null,
    has_api_key: false,
    key_needs_replacement: false,
    connection_revision: "0",
    connection_error: null,
    checked_at: null,
  };
}

export const searxng = provider("searxng", "SearXNG");
export const brave = {
  ...provider("brave", "Brave Search"),
  key_url: "https://brave.example/key",
  terms_url: "https://brave.example/terms",
  has_api_key: true,
  connection_revision: "1",
  checked_at: 1_700_000_000,
};
export const tavily = {
  ...provider("tavily", "Tavily"),
  key_url: "https://tavily.example/key",
  terms_url: "https://tavily.example/terms",
};

export const settings = {
  providers: [searxng, brave, tavily],
  default_provider: null,
  credentials_available: true,
  communities: [
    { domain: "printables.com", name: "Printables", custom: false },
    { domain: "models.example", name: "Model Club", custom: true },
  ],
} satisfies DiscoverSettings;
