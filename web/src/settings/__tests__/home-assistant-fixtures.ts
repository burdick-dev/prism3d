import { fakeApi } from "../../__tests__/fake-api";

export const connectionPath = "/api/settings/home-assistant";
export const testPath = `${connectionPath}/test`;
export const devicesPath = `${connectionPath}/devices`;
export const powerPath = `${connectionPath}/power`;
export const climatePath = "/api/filament/place-climate";
export const url = "https://home-assistant.example";
export const revision = "4881017c-186c-488e-86aa-93605f77bce9";
// A valid, distinct discovery source proves the binding uses it, not the saved form's URL.
export const source = "https://home-assistant.example/ha";
export const sourceId = "51731143-19dd-4a22-9915-5d7c5cd243cf";
export const token = "example-token-not-a-secret";

export function homeAssistantApi(saved: string | null = null) {
  return fakeApi({
    "GET /api/sign-in-policy": { body: { required: false } },
    "GET /api/sign-in": { body: { passkeys: true, providers: [], setup: false } },
    "GET /api/identity-providers": { body: [] },
    "GET /api/people": { body: { you: null, people: [], invites: [] } },
    "GET /api/ai/providers": { body: { providers: [], keeps_keys: true } },
    "GET /api/printers": { body: [] },
    "GET /api/filament/places": { body: { places: [], not_placed: [] } },
    [`GET ${connectionPath}`]: {
      body: saved
        ? { url: saved, token_saved: true, revision, status: { state: "connected" } }
        : { url: null, token_saved: false },
    },
    [`GET ${powerPath}`]: { body: { bindings: [] } },
    [`GET ${climatePath}`]: { body: { bindings: [] } },
  });
}
