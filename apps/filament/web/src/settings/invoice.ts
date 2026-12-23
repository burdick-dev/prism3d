import type { Mutation, RequestContext, Resource } from "@prism3d/shared/runtime";
import { answer, host, list, nullableText, Refusal, record, send, text } from "./transport";

export const kindLabel = {
  anthropic: "Anthropic",
  openai: "OpenAI",
  gemini: "Google Gemini",
  xai: "xAI",
  chatgpt: "ChatGPT",
  openai_compatible: "OpenAI-compatible",
};

type Kind = keyof typeof kindLabel;
export type Provider = {
  id: string;
  kind: Kind;
  address: string | null;
  shared: boolean;
  updated_at: string;
};

export type Model = { id: string; name: string };
export type Pick = { provider: string; model: string };
type Choice = Pick & { kind: Kind; address: string | null; shared: boolean };
export type Role = "preferred" | "backup";
export type Choices = Record<Role, Choice | null>;
export type Change = Partial<Record<Role, Pick | null>>;

export const unreadChoices = "Could not read your invoice models.";
export const unreadProviders = "Could not read the AI providers.";
export const unsaved = "Could not save your invoice models.";

function kind(value: unknown): value is Kind {
  return text(value) && Object.hasOwn(kindLabel, value);
}

function provider(value: unknown): value is Provider {
  if (!record(value)) return false;
  const { id, kind: type, address, shared, updated_at } = value;
  return text(id) && kind(type) && nullableText(address) && typeof shared === "boolean" && text(updated_at);
}

function choice(value: unknown): value is Choice | null {
  if (value === null) return true;
  if (!record(value)) return false;
  const { model, provider: id, kind: type, address, shared } = value;
  return text(model) && text(id) && kind(type) && nullableText(address) && typeof shared === "boolean";
}

/** General owns the roster; use its same key and keep the whole answer in the runtime. */
export const providers: Resource<{ providers: Provider[]; keeps_keys: boolean }> = {
  owner: host,
  key: ["ai", "providers"],
  staleTime: 0,
  async read(context) {
    const { providers, keeps_keys } = await answer(await send(context, "ai/providers"), unreadProviders);
    if (typeof keeps_keys !== "boolean") throw new TypeError("Invalid AI provider roster");
    return { providers: list(providers, provider), keeps_keys };
  },
};

const path = "ai/models/invoice";

async function readChoices(context: RequestContext, change?: Change) {
  const { preferred, backup } = await answer(
    await send(context, path, change ? "PUT" : "GET", change),
    change ? unsaved : unreadChoices,
  );
  if (!choice(preferred) || !choice(backup)) throw new TypeError("Invalid invoice model choices");
  return { preferred, backup };
}

export const choices: Resource<Choices> = {
  owner: host,
  key: ["ai", "models", "invoice"],
  staleTime: 0,
  read: readChoices,
};

export const saveChoices: Mutation<Change, Choices> = {
  owner: host,
  record: () => choices.key,
  write: (change, context) => readChoices(context, change),
  effects(saved, _, cache) {
    cache.replace(choices, saved);
  },
};

function model(value: unknown): value is Model {
  return record(value) && text(value["id"]) && text(value["name"]);
}

export function models(id: string): Resource<Model[]> {
  return {
    owner: host,
    key: [...providers.key, id, "models"],
    staleTime: 0,
    async read(context) {
      const body = await answer(
        await send(context, `ai/providers/${encodeURIComponent(id)}/models`),
        "Could not read this provider's models.",
      );
      return list(body["models"], model);
    },
  };
}

/** Only a temporary discovery failure can be resolved by retrying. */
export function connectionProblem(error: Error) {
  if (error instanceof Refusal) {
    if (error.status === 404)
      return { reason: "gone", manage: "This provider is no longer available. Connect a provider in General." };
    if (error.status === 409) {
      return {
        reason: "settings_key",
        manage:
          "This server cannot keep a provider key: it has no settings key, or not the one saved keys were sealed with. An Admin can fix this; the server’s log says which. A shared local service that needs no key still works.",
      };
    }
    if (error.code === "sign_in_again" || error.code === "plan_not_shared") {
      return { reason: "sign_in_again", manage: "Sign in again or connect another provider." };
    }
    if (error.code === "key_refused") {
      return { reason: "key_refused", manage: "The provider refused the saved key, so its models are not listed." };
    }
  }
  return { reason: "unreachable", manage: null };
}
