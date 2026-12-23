import { type Kind, type Provider, readProviders } from "../ai-providers/api";
import { type Result, requestJson } from "../home-assistant/api";

const path = "/api/ai/models/invoice";

/** A chosen model on the connection `provider`, which a choice never outlives. */
export type Choice = {
  kind: Kind;
  address: string | null;
  /** Whether it is on the workshop's shared local service rather than the person's own provider. */
  shared: boolean;
  model: string;
  provider: string;
};

export type Choices = { preferred: Choice | null; backup: Choice | null };

/** A model a connected provider offers. */
export type Model = { id: string; name: string };

export type Pick = { provider: string; model: string };

/** A change to the choices: a role left out keeps its choice, and null clears it. */
export type Change = { preferred?: Pick | null; backup?: Pick | null };

export function readChoices(signal?: AbortSignal) {
  return requestJson<Choices>(path, "Could not read your invoice models.", { signal, signIn: false });
}

export function changeChoices(change: Change) {
  return requestJson<Choices>(path, "Could not save your invoice models.", { method: "PUT", body: change });
}

export async function readModels(provider: string, signal?: AbortSignal) {
  const offered = await requestJson<{ models: Model[] }>(
    `/api/ai/providers/${provider}/models`,
    "Could not read this provider's models.",
    { signal },
  );
  return offered.ok ? { ...offered, data: offered.data.models } : offered;
}

/** What the card needs: the person's choices and the providers they may use. */
export type Setup = { choices: Choices; providers: Provider[] };

export async function readSetup(signal: AbortSignal): Promise<Result<Setup>> {
  const [choices, providers] = await Promise.all([readChoices(signal), readProviders(signal)]);
  if (!choices.ok) return choices;
  if (!providers.ok) return providers;
  return { ok: true, data: { choices: choices.data, providers: providers.data.providers } };
}
