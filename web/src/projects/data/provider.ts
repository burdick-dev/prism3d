import type { DiscoverSettings } from "./api";

/** The service puts the built-in provider first when the deployment includes it. */
export function availableProviders({ providers, credentials_available }: DiscoverSettings) {
  return providers.filter(
    (provider) =>
      provider.id === "searxng" || (credentials_available && provider.has_api_key && !provider.key_needs_replacement),
  );
}
