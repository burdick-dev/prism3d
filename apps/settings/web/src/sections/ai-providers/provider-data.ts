export const kindLabel = {
  anthropic: "Anthropic",
  openai: "OpenAI",
  gemini: "Google Gemini",
  xai: "xAI",
  chatgpt: "ChatGPT",
  openai_compatible: "OpenAI-compatible",
};

export type Kind = keyof typeof kindLabel;
export type ProviderId = string;

/** The host never returns the key, only whether one is saved. */
export type Provider = {
  readonly id: ProviderId;
  readonly kind: Kind;
  readonly address: string | null;
  readonly confirmed_host: string | null;
  readonly has_key: boolean;
  readonly shared: boolean;
  readonly updated_at: string;
};

export type Providers = { readonly providers: readonly Provider[]; readonly keeps_keys: boolean };
export type Draft = { readonly address: string; readonly key: string };
export type Problem = { readonly message: string; readonly code?: string | undefined };

export function audience(shared: boolean) {
  return shared ? "Shared local service · everyone in the workshop can use it" : "Your profile · only you can use it";
}

export function providerName(provider: Provider) {
  const label = kindLabel[provider.kind];
  return provider.address ? `${label} · ${provider.address}` : label;
}

export const settingsKeyHelp =
  "This server cannot keep a provider key: it has no settings key, or not the one saved keys were sealed with. An Admin can fix this; the server’s log says which. A shared local service that needs no key still works.";

export const manageUsage = "https://chatgpt.com/settings/usage";
export const learnMore = "https://help.openai.com";
