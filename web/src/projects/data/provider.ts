import { canUseProvider, providerName } from "../../settings/projects/legacy/providers";
import type { DiscoverSettings, SearxngEngines } from "./api";
import { engineSetupIssue } from "./searxng";

export { providerName } from "../../settings/projects/legacy/providers";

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
