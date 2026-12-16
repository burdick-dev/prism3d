import type { DiscoverSettings } from "../../projects/data/api";
import { activeProvider } from "../../projects/data/provider";

export function providerDraft(settings: DiscoverSettings, selected: string | undefined, key: string) {
  const choice = settings.providers.find(({ id }) => id === (selected ?? settings.provider));
  if (!choice || !settings.credentials_available) return { choice, reuse: false };

  const reuse = choice === activeProvider(settings);
  const apiKey = key.trim();
  if (apiKey) {
    return {
      choice,
      reuse,
      test: { provider: choice.id, key: apiKey },
      save: { action: "save_provider" as const, provider: choice.id, api_key: apiKey },
    };
  }
  return { choice, reuse, test: reuse ? { provider: choice.id } : undefined };
}
