import type { DiscoverSettings } from "./api";

export function activeProvider(settings: DiscoverSettings) {
  if (!settings.credentials_available || !settings.has_api_key || settings.key_needs_replacement) return undefined;
  return settings.providers.find(({ id }) => id === settings.provider);
}
