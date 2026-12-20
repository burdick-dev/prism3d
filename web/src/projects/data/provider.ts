import type { DiscoverSettings, SearchProviderInfo, SearxngEngines } from "./api";
import { engineSetupIssue, missingEngines } from "./searxng";

const names = new Map([
  ["searxng", "SearXNG"],
  ["brave", "Brave Search"],
  ["tavily", "Tavily"],
  ["serper", "Serper"],
]);

export function providerName(id: string) {
  return names.get(id) ?? "Saved search provider";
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

/** Preserve the service's order when no preference was saved. */
export function availableProviders(settings: DiscoverSettings, catalog?: SearxngEngines | null) {
  return settings.providers.filter((provider) => canUseProvider(settings, provider, catalog));
}

export function hasBuiltInSearch(settings: DiscoverSettings) {
  return settings.providers.some(({ id }) => id === "searxng");
}

export function initialProvider(settings: DiscoverSettings, catalog?: SearxngEngines | null) {
  if (settings.default_provider) return settings.default_provider;
  const [first] = availableProviders(settings, catalog);
  // Keep the built-in setup screen reachable when there is nothing to use yet.
  return first?.id ?? (hasBuiltInSearch(settings) ? "searxng" : undefined);
}

export function visitProvider(
  settings: DiscoverSettings,
  catalog: SearxngEngines | null | undefined,
  selected: string,
  blocked: ReadonlySet<string>,
) {
  const builtin = selected === "searxng" && hasBuiltInSearch(settings);
  const engines = builtin ? engineSetupIssue(catalog) : undefined;
  const isDefault = settings.default_provider === selected;
  const available = new Set(availableProviders(settings, catalog).map(({ id }) => id));
  for (const id of blocked) available.delete(id);
  const name = settings.providers.find(({ id }) => id === selected)?.name ?? providerName(selected);
  return {
    name,
    isDefault,
    available,
    engines,
    needsSetup: builtin ? isDefault && Boolean(engines) : !available.has(selected),
    canSwitch: [...available].some((id) => id !== selected),
  };
}
