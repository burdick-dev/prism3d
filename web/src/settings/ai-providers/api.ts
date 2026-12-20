import { requestEmpty, requestJson } from "../home-assistant/api";

const path = "/api/ai/providers";

export type Kind = "anthropic" | "openai" | "gemini" | "xai" | "openai_compatible";

/** A connected provider as Settings sees it: never its key, only whether one is saved. */
export type Provider = {
  id: string;
  kind: Kind;
  address: string | null;
  confirmed_host: string | null;
  has_key: boolean;
  updated_at: string;
};

export type Providers = { providers: Provider[]; keeps_keys: boolean };

/**
 * What Connect or Check and save sends. An edit leaves out the kind, which never changes, and names the provider's
 * `updated_at` as its revision, so the server refuses it if someone changed the provider meanwhile.
 */
export type ProviderForm = { address?: string; confirmed_host?: string; key?: string; revision?: string };

export const kindLabel: Record<Kind, string> = {
  anthropic: "Anthropic",
  openai: "OpenAI",
  gemini: "Google Gemini",
  xai: "xAI",
  openai_compatible: "OpenAI-compatible",
};

/** One line per connection, as "Anthropic" or "OpenAI-compatible · http://ollama:11434/v1". */
export function providerName(provider: Provider) {
  const label = kindLabel[provider.kind];
  return provider.address ? `${label} · ${provider.address}` : label;
}

export function readProviders(signal?: AbortSignal) {
  // In a workshop open without sign-in, a visitor with no profile is refused here; the rest of Settings stays.
  return requestJson<Providers>(path, "Could not read the AI providers.", { signal, signIn: false });
}

export function addProvider(kind: Kind, form: ProviderForm, signal: AbortSignal) {
  return requestJson<Provider>(path, "Could not connect the provider.", {
    method: "POST",
    body: { kind, ...form },
    signal,
    redact: form.key,
  });
}

export function changeProvider(id: string, form: ProviderForm, signal: AbortSignal) {
  return requestJson<Provider>(`${path}/${id}`, "Could not change the provider.", {
    method: "PUT",
    body: form,
    signal,
    redact: form.key,
  });
}

export function removeProvider(id: string) {
  return requestEmpty(`${path}/${id}`, "Could not remove the provider.", { method: "DELETE" });
}
