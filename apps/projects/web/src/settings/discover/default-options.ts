import type { DiscoverSettings, Engines, SearchProvider } from "./api";

export type ProviderOption = { id: string; name: string; usable: boolean; detail: string };
export type ProviderMode = "list" | "entry" | "linked" | "summary" | "picker";

const names = new Map([
  ["searxng", "SearXNG"],
  ["brave", "Brave Search"],
  ["tavily", "Tavily"],
  ["serper", "Serper"],
]);

export function missingEngines({ available, selected }: Engines) {
  return available ? selected.filter((name) => !available.includes(name)) : [];
}

export function defaultOptions(settings: DiscoverSettings, catalog?: Engines | null) {
  const usable: ProviderOption[] = [];
  const unavailable: ProviderOption[] = [];
  for (const provider of settings.providers) {
    const canUse = canUseProvider(settings, provider, catalog);
    const detail = providerDetail(settings, provider, canUse, catalog);
    (canUse ? usable : unavailable).push({ id: provider.id, name: provider.name, usable: canUse, detail });
  }
  const id = settings.default_provider;
  const current = [...usable, ...unavailable].find((option) => option.id === id);
  const removed =
    id && !current
      ? {
          id,
          name: names.get(id) ?? "Saved search provider",
          usable: false,
          detail: "No longer available in Search providers",
        }
      : undefined;
  if (removed) unavailable.push(removed);
  return { current: current ?? removed, first: usable[0], options: [...usable, ...unavailable] };
}

export function providerView(
  mode: ProviderMode,
  { current, first }: ReturnType<typeof defaultOptions>,
  loading: boolean,
) {
  if (mode !== "entry" && mode !== "linked") return mode;
  if (needsEngineCatalog(current, loading)) return "loading";
  const pick = mode === "entry" ? current?.usable : !current && first;
  return pick ? "picker" : "summary";
}

function needsEngineCatalog(current: ProviderOption | undefined, loading: boolean) {
  return loading && (!current || current.id === "searxng");
}

export function canManageDefault(settings: DiscoverSettings, current?: ProviderOption): current is ProviderOption {
  if (!current || current.usable) return false;
  return current.id === "searxng" || settings.providers.some(({ id }) => id === current.id);
}

function canUseProvider(settings: DiscoverSettings, provider: SearchProvider, catalog?: Engines | null) {
  if (provider.id === "searxng") return Boolean(catalog?.selected.length && !missingEngines(catalog).length);
  return (
    settings.credentials_available && provider.has_api_key && !provider.key_needs_replacement && !provider.key_refused
  );
}

function providerDetail(
  settings: DiscoverSettings,
  provider: SearchProvider,
  usable: boolean,
  catalog: Engines | null | undefined,
) {
  if (provider.id === "searxng") return engineDetail(catalog);
  if (usable) return provider.checked_at === null || provider.connection_error ? "Key saved" : "Connected";
  if (!settings.credentials_available) return "Hosted search unavailable";
  if (provider.key_needs_replacement || provider.key_refused) return "Key unavailable · Replace it in Search providers";
  return "Not added · Add it in Search providers first";
}

function engineDetail(catalog?: Engines | null) {
  if (catalog === undefined) return "Loading search engines…";
  if (catalog === null) return "Engine selection unavailable";
  if (!catalog.selected.length) return "No engines chosen · Choose engines in Search providers first";
  const missing = missingEngines(catalog);
  if (missing.length) return `Engines no longer available: ${missing.join(", ")} · Change engines in Search providers`;
  return `Built in · Engines: ${catalog.selected.join(", ")}`;
}
