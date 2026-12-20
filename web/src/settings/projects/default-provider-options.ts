import type { DiscoverSettings, SearchProviderInfo, SearxngEngines } from "../../projects/data/api";
import { canUseProvider, providerName } from "../../projects/data/provider";
import { missingEngines } from "../../projects/data/searxng";

export type ProviderOption = { id: string; name: string; usable: boolean; detail: string };

export function providerRowId(id: string) {
  return `discover-provider-${id}`;
}

export function defaultProviderOptions(settings: DiscoverSettings, catalog?: SearxngEngines | null) {
  const usable: ProviderOption[] = [];
  const unavailable: ProviderOption[] = [];
  for (const provider of settings.providers) {
    const canUse = canUseProvider(settings, provider, catalog);
    const detail = providerDetail(settings, provider, canUse, catalog);
    (canUse ? usable : unavailable).push({ id: provider.id, name: provider.name, usable: canUse, detail });
  }

  const id = settings.default_provider ?? null;
  const current = id === null ? undefined : [...usable, ...unavailable].find((option) => option.id === id);
  const removed =
    id !== null && !current
      ? { id, name: providerName(id), usable: false, detail: "No longer available in Search providers" }
      : undefined;
  if (removed) unavailable.push(removed);
  return { current: current ?? removed, first: usable[0], options: [...usable, ...unavailable] };
}

function providerDetail(
  settings: DiscoverSettings,
  provider: SearchProviderInfo,
  usable: boolean,
  catalog: SearxngEngines | null | undefined,
) {
  if (provider.id === "searxng") return engineDetail(catalog);
  if (usable) return provider.checked_at === null || provider.connection_error ? "Key saved" : "Connected";
  if (!settings.credentials_available) return "Hosted search unavailable";
  if (provider.key_needs_replacement || provider.key_refused) return "Key unavailable · Replace it in Search providers";
  return "Not added · Add it in Search providers first";
}

function engineDetail(catalog: SearxngEngines | null | undefined) {
  if (catalog === undefined) return "Loading search engines…";
  if (catalog === null) return "Engine selection unavailable";
  if (!catalog.selected.length) return "No engines chosen · Choose engines in Search providers first";
  const missing = missingEngines(catalog);
  if (missing.length) return `Engines no longer available: ${missing.join(", ")} · Change engines in Search providers`;
  return `Built in · Engines: ${catalog.selected.join(", ")}`;
}
