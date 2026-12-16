import type { DiscoverSettings } from "../data/api";

export const settingsPath = "/api/projects/discover/settings";
export const searchPath = "/api/projects/discover/search";
export const testPath = "/api/projects/discover/test";

export const settings = {
  providers: [
    {
      id: "brave",
      name: "Brave Search",
      key_url: "https://brave.example/key",
      terms_url: "https://brave.example/terms",
    },
    {
      id: "another",
      name: "Other supported search",
      key_url: "https://search.example/key",
      terms_url: "https://search.example/terms",
    },
  ],
  provider: "brave",
  has_api_key: true,
  key_needs_replacement: false,
  credentials_available: true,
  communities: [
    { domain: "printables.com", name: "Printables", custom: false },
    { domain: "models.example", name: "Model Club", custom: true },
  ],
} satisfies DiscoverSettings;
