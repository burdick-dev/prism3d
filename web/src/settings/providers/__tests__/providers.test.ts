import { describe, expect, test } from "bun:test";
import {
  applyPreset,
  clearedDraft,
  type Preset,
  type Provider,
  providerBody,
  saveResult,
  toggleResult,
  turnOffLocked,
} from "../providers";

const google: Preset = {
  name: "Google",
  protocol: "oidc",
  issuer_url: "https://accounts.google.com",
  authorize_url: null,
  token_url: null,
  user_url: null,
  scope: "openid profile email",
  response_mode: "query",
};

const github: Preset = {
  name: "GitHub",
  protocol: "oauth2",
  issuer_url: null,
  authorize_url: "https://github.com/login/oauth/authorize",
  token_url: "https://github.com/login/oauth/access_token",
  user_url: "https://api.github.com/user",
  scope: "read:user",
  response_mode: "query",
};

function provider(overrides: Partial<Provider> = {}): Provider {
  return {
    id: "workshop",
    name: "Workshop",
    protocol: "oidc",
    enabled: true,
    issuer_url: "https://issuer.example",
    authorize_url: null,
    token_url: null,
    user_url: null,
    scope: "openid",
    response_mode: "query",
    client_id: "client-id-should-not-show",
    ...overrides,
  };
}

describe("provider settings", () => {
  test("a preset fills the addresses and leaves the secret blank", () => {
    const draft = applyPreset(github);
    expect(draft.client_id).toBe("");
    expect(draft.client_secret).toBe("");
    const body = providerBody(applyPreset(google));
    expect(body.issuer_url).toBe("https://accounts.google.com");
    expect(body.authorize_url).toBeNull();
    expect(body.client_secret).toBe("");
  });

  test("switching to OIDC does not send the OAuth addresses", () => {
    const body = providerBody({ ...applyPreset(github), protocol: "oidc", issuer_url: "https://issuer.example" });
    expect(body.issuer_url).toBe("https://issuer.example");
    expect(body.authorize_url).toBeNull();
    expect(body.token_url).toBeNull();
    expect(body.user_url).toBeNull();
  });

  test("cancelling the form forgets the secret", () => {
    const cleared = clearedDraft();
    expect(cleared.selected).toBe("Custom");
    expect(cleared.draft.client_secret).toBe("");
    expect(cleared.draft.client_id).toBe("");
    expect(cleared.draft.name).toBe("");
  });

  test("the last enabled provider stays on only while sign-in is required", () => {
    expect(turnOffLocked(false, [provider()], provider().id)).toBe(false);
    expect(turnOffLocked(true, [provider()], provider().id)).toBe(true);
    const two = [provider(), provider({ id: "github", name: "GitHub", enabled: false })];
    expect(turnOffLocked(true, two, "workshop")).toBe(true);
    expect(turnOffLocked(true, two, "github")).toBe(false);
    two[1].enabled = true;
    expect(turnOffLocked(true, two, "workshop")).toBe(false);
  });

  test("a refused save stays on the form and a lost connection says to check the list", () => {
    expect(saveResult(201)).toEqual({ kind: "saved" });
    expect(saveResult(401)).toEqual({ kind: "unauthorized" });
    expect(saveResult(400)).toEqual({ kind: "rejected" });
    expect(saveResult(null)).toEqual({ kind: "lost" });
    expect(toggleResult(204)).toEqual({ kind: "saved" });
    expect(toggleResult(403)).toEqual({ kind: "unauthorized" });
    expect(toggleResult(409)).toEqual({ kind: "conflict" });
    expect(toggleResult(500)).toEqual({ kind: "failed" });
    expect(toggleResult(null)).toEqual({ kind: "failed" });
  });
});
