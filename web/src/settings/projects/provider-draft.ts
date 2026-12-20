import type { DiscoverSettings, SettingsAction } from "../../projects/data/api";
import { activeProvider } from "../../projects/data/provider";

export type ProviderSubmission =
  | Extract<SettingsAction, { action: "save_provider" }>
  | { action: "test_saved"; provider: string };

export function providerDraft(
  settings: DiscoverSettings,
  selected: string | undefined,
  key: string,
  replacing: boolean,
) {
  const provider = selected ?? settings.provider ?? settings.providers[0]?.id;
  const choice = settings.providers.find(({ id }) => id === provider);
  const sameProvider = settings.has_api_key && Boolean(choice && choice.id === settings.provider);
  const showKey = !sameProvider || replacing;
  const fields = { choice, sameProvider, showKey, submit: undefined as ProviderSubmission | undefined };
  if (!choice || !settings.credentials_available) return fields;
  if (!showKey) {
    const submit = activeProvider(settings) ? { action: "test_saved" as const, provider: choice.id } : undefined;
    return { ...fields, submit };
  }
  const apiKey = key.trim();
  const submit = apiKey ? { action: "save_provider" as const, provider: choice.id, api_key: apiKey } : undefined;
  return { ...fields, submit };
}
