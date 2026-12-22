import { requestEmpty, requestJson } from "../home-assistant/api";

const path = "/api/ai/providers";

export type Kind = "anthropic" | "openai" | "gemini" | "xai" | "chatgpt" | "openai_compatible";

/** A connected provider as Settings sees it: never its key, only whether one is saved. */
export type Provider = {
  id: string;
  kind: Kind;
  address: string | null;
  confirmed_host: string | null;
  has_key: boolean;
  /** The workshop's local service, for every profile, rather than the person's own. */
  shared: boolean;
  updated_at: string;
};

/** Who can use a connection: the person alone, or, for a local service with no key, everyone in the workshop. */
export function audience(shared: boolean) {
  return shared ? "Shared local service · everyone in the workshop can use it" : "Your profile · only you can use it";
}

export type Providers = { providers: Provider[]; keeps_keys: boolean };

export const settingsKeyHelp =
  "This server cannot keep a provider key: it has no settings key, or not the one saved keys were sealed with. An Admin can fix this; the server’s log says which. A shared local service that needs no key still works.";

/**
 * What Connect or Check and save sends. An edit leaves out the kind, which never changes, and names the provider's
 * `updated_at` as its revision, so the server refuses it if someone changed the provider meanwhile.
 */
export type ProviderForm = {
  address?: string;
  confirmed_host?: string | undefined;
  key?: string | undefined;
  revision?: string | undefined;
};

export const kindLabel: Record<Kind, string> = {
  anthropic: "Anthropic",
  openai: "OpenAI",
  gemini: "Google Gemini",
  xai: "xAI",
  chatgpt: "ChatGPT",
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

/** Where the person sees and limits Prism3D's share of their ChatGPT plan, and OpenAI's help. */
export const manageUsage = "https://chatgpt.com/settings/usage";
export const learnMore = "https://help.openai.com";

/** Starts a ChatGPT sign-in; answers the address that opens it at ChatGPT, in a new tab. */
export function startChatgpt(replacing?: Provider) {
  const body = replacing ? { replacing: { id: replacing.id, revision: replacing.updated_at } } : {};
  return requestJson<{ address: string }>(`${chatgpt}/sign-in`, "Could not start the ChatGPT sign-in.", {
    method: "POST",
    body,
  });
}

/** Finishes a sign-in from the address of the page that didn't load, which carries its one-time code. */
export function finishChatgpt(address: string, signal: AbortSignal) {
  return requestJson<Provider>(`${chatgpt}/sign-in/finish`, "Could not finish the ChatGPT sign-in.", {
    method: "POST",
    body: { address },
    signal,
    redact: address,
  });
}

const chatgpt = "/api/ai/chatgpt";
