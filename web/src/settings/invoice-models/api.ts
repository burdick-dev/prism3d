import type { Kind } from "../ai-providers/api";
import { requestJson } from "../home-assistant/api";

const path = "/api/ai/models/invoice";

/** A chosen model: `provider` is the connection it is on now, or null while that provider is not connected. */
export type Choice = {
  kind: Kind;
  address: string | null;
  /** Whether it is on the workshop's shared local service rather than the person's own provider. */
  shared: boolean;
  model: string;
  provider: string | null;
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
