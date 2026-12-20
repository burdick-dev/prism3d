import { fakeApi } from "../../../__tests__/fake-api";
import { anthropic, ollama } from "../../ai-providers/__tests__/fixtures";
import type { Provider } from "../../ai-providers/api";
import type { Choice, Choices, Model } from "../api";

export { anthropic, ollama };
export const choicesPath = "/api/ai/models/invoice";
export const modelsPath = (provider: Provider) => `/api/ai/providers/${provider.id}/models`;

export const claudeModels: Model[] = [
  { id: "claude-sonnet-5-5", name: "Claude Sonnet 5.5" },
  { id: "claude-haiku-5-5", name: "Claude Haiku 5.5" },
];
export const localModels: Model[] = [{ id: "qwen3-vl", name: "qwen3-vl" }];

export function on(provider: Provider, model: string): Choice {
  return { kind: provider.kind, address: provider.address, shared: provider.shared, model, provider: provider.id };
}

export const none: Choices = { preferred: null, backup: null };

/** Ada's providers, choices and each provider's list. */
export function invoiceApi(providers: Provider[], choices: Choices = none) {
  const api = fakeApi({
    "GET /api/ai/providers": { body: { providers, keeps_keys: true } },
    [`GET ${choicesPath}`]: { body: choices },
    [`GET ${modelsPath(anthropic)}`]: { body: { models: claudeModels } },
    [`GET ${modelsPath(ollama)}`]: { body: { models: localModels } },
  });
  return api;
}
