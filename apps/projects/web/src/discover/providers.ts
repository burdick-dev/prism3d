import type { DiscoverSettings, Engines } from "../settings/discover/api";
import { defaultOptions, missingEngines } from "../settings/discover/default-options";
import type { EngineSetupIssue } from "./data";

export function hasBuiltIn(settings?: DiscoverSettings) {
  return settings?.providers.some(({ id }) => id === "searxng") ?? false;
}

export function engineIssue(catalog?: Engines | null): EngineSetupIssue | undefined {
  if (!catalog) return;
  if (!catalog.selected.length) return "searxng_engines_required";
  if (missingEngines(catalog).length) return "searxng_engines_missing";
  return undefined;
}

export function providerChoices(
  settings: DiscoverSettings,
  catalog: Engines | null | undefined,
  loadingEngines: boolean,
  blocked: ReadonlySet<string>,
  staged: string | undefined,
) {
  const { current, first, options } = defaultOptions(settings, catalog);
  const selected = staged ?? current?.id ?? first?.id ?? (hasBuiltIn(settings) ? "searxng" : undefined);
  const inOrder = settings.providers.map(({ id }) => id);
  const choices = options.map((option) => {
    const loading = option.id === "searxng" && loadingEngines;
    const usable = !loading && option.usable && !blocked.has(option.id);
    const isDefault = option.id === current?.id;
    const saved = settings.providers.find(({ id }) => id === option.id)?.has_api_key;
    return {
      id: option.id,
      name: option.name,
      usable,
      isDefault,
      label: optionLabel(option.name, { usable, loading, isDefault, saved: Boolean(saved) }),
    };
  });
  // The Settings picker groups usable and unavailable providers. Discover
  // keeps the service order, including after an option becomes usable.
  choices.sort((a, b) => inOrder.indexOf(a.id) - inOrder.indexOf(b.id));
  const active = choices.find(({ id }) => id === selected);
  return { choices, active, canSwitch: choices.some(({ id, usable }) => usable && id !== selected) };
}

interface LabelState {
  usable: boolean;
  loading: boolean;
  isDefault: boolean;
  saved: boolean;
}

function optionLabel(name: string, { usable, loading, isDefault, saved }: LabelState) {
  if (loading) return `${name} · Checking engines…`;
  if (!usable) return `${name} · ${saved || isDefault ? "Setup needed" : "Not configured"}`;
  return isDefault ? `${name} · Your default` : name;
}
