import type { DiscoverSettings, SearchProviderInfo, SettingsAction } from "../../projects/data/api";
import { activeProvider } from "../../projects/data/provider";

export type ProviderSubmission =
  | Extract<SettingsAction, { action: "save_provider" }>
  | { action: "test_saved"; provider: string };

export type ProviderKeyMode = "new" | "saved" | "replace";

export function providerDraft(
  settings: DiscoverSettings,
  selected: string | undefined,
  key: string,
  replacing: boolean,
) {
  const provider = selected ?? settings.provider ?? settings.providers[0]?.id;
  const choice = settings.providers.find(({ id }) => id === provider);
  const keyMode = providerKeyMode(settings, choice, replacing);
  return { choice, keyMode, submit: providerSubmission(settings, choice, keyMode, key) };
}

function providerKeyMode(
  settings: DiscoverSettings,
  choice: SearchProviderInfo | undefined,
  replacing: boolean,
): ProviderKeyMode {
  if (!settings.has_api_key || choice?.id !== settings.provider) return "new";
  return replacing ? "replace" : "saved";
}

function providerSubmission(
  settings: DiscoverSettings,
  choice: SearchProviderInfo | undefined,
  keyMode: ProviderKeyMode,
  key: string,
): ProviderSubmission | undefined {
  if (keyMode === "saved") {
    const saved = activeProvider(settings);
    return saved ? { action: "test_saved", provider: saved.id } : undefined;
  }
  if (!choice || !settings.credentials_available) return;
  const apiKey = key.trim();
  return apiKey ? { action: "save_provider", provider: choice.id, api_key: apiKey } : undefined;
}
