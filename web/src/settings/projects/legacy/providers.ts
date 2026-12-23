import type { DiscoverSettings, SearchProviderInfo, SearxngEngines } from "./discover-api";

const names = new Map([
  ["searxng", "SearXNG"],
  ["brave", "Brave Search"],
  ["tavily", "Tavily"],
  ["serper", "Serper"],
]);

export function providerName(id: string) {
  return names.get(id) ?? "Saved search provider";
}

export function missingEngines({ available, selected }: SearxngEngines) {
  return available ? selected.filter((name) => !available.includes(name)) : [];
}

export function canUseProvider(
  settings: DiscoverSettings,
  provider: SearchProviderInfo,
  catalog?: SearxngEngines | null,
): boolean {
  if (provider.id === "searxng") {
    return Boolean(catalog?.selected.length && missingEngines(catalog).length === 0);
  }
  return (
    settings.credentials_available && provider.has_api_key && !provider.key_needs_replacement && !provider.key_refused
  );
}
