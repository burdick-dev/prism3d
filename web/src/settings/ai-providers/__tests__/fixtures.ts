import { fakeApi } from "../../../__tests__/fake-api";
import type { Provider } from "../api";

export const path = "/api/ai/providers";
export const key = "example-key-not-a-secret";

export const anthropic: Provider = {
  id: "8f0c7c56-0f47-4c3a-9f61-3a3f7f4fd001",
  kind: "anthropic",
  address: null,
  confirmed_host: null,
  has_key: true,
  shared: false,
  updated_at: "2026-12-19T10:00:00Z",
};

export const ollama: Provider = {
  id: "8f0c7c56-0f47-4c3a-9f61-3a3f7f4fd002",
  kind: "openai_compatible",
  address: "http://ollama:11434/v1",
  confirmed_host: "ollama:11434",
  has_key: false,
  shared: true,
  updated_at: "2026-12-19T10:00:00Z",
};

/** A local server with a key: the person's own, never the workshop's. */
export const router: Provider = {
  id: "8f0c7c56-0f47-4c3a-9f61-3a3f7f4fd004",
  kind: "openai_compatible",
  address: "http://router.local:4000/v1",
  confirmed_host: "router.local:4000",
  has_key: true,
  shared: false,
  updated_at: "2026-12-19T10:00:00Z",
};

export function providersApi(providers: Provider[] = [], keeps_keys = true) {
  return fakeApi({ [`GET ${path}`]: { body: { providers, keeps_keys } } });
}
