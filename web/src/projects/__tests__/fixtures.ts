import type { DiscoverSettings } from "../data/api";

export const settingsPath = "/api/projects/discover/settings";
export const searchPath = "/api/projects/discover/search";
export const enginesPath = "/api/projects/discover/searxng";
export const testPath = "/api/projects/discover/test";
export const storagePath = "/api/projects/storage/destinations";
export const storageSettingsPath = "/api/projects/storage/settings";
export const workshop = {
  id: "workshop",
  name: "Workshop Library",
  kind: "bundled",
  is_default: true,
  available: true,
};
export const archive = { id: "nas", name: "Design Archive", kind: "filesystem", is_default: false, available: true };
export const offline = { id: "remote", name: "Offsite Storage", kind: "external", is_default: false, available: false };
export const oneLocation = { [`GET ${storagePath}`]: { body: { locations: [workshop] } } };

export const searxng = {
  id: "searxng",
  name: "SearXNG",
  key_url: null,
  terms_url: null,
  has_api_key: false,
  key_needs_replacement: false,
  connection_revision: "0",
  connection_error: null,
  checked_at: null,
};
export const brave = {
  id: "brave",
  name: "Brave Search",
  key_url: "https://brave.example/key",
  terms_url: "https://brave.example/terms",
  has_api_key: true,
  key_needs_replacement: false,
  connection_revision: "1",
  connection_error: null,
  checked_at: 1_700_000_000,
};
export const tavily = {
  id: "tavily",
  name: "Tavily",
  key_url: "https://tavily.example/key",
  terms_url: "https://tavily.example/terms",
  has_api_key: false,
  key_needs_replacement: false,
  connection_revision: "0",
  connection_error: null,
  checked_at: null,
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

export const configuredEngines = {
  [`GET ${enginesPath}`]: { body: { available: ["Engine one"], selected: ["Engine one"] } },
};

export const withMakerWorld = {
  ...settings,
  communities: [...settings.communities, { name: "MakerWorld", domain: "makerworld.com", custom: false }],
};

export const emptyPage = { results: [], partial: false, next_page: null };
