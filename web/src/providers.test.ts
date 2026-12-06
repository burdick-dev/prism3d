import { describe, expect, test } from "bun:test";
import {
  applyPreset,
  providerBody,
  signInError,
  signInStart,
  turnOffLocked,
  type Preset,
} from "./providers";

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

describe("sign-in", () => {
  test("sends the person to the provider and keeps the return path", () => {
    expect(signInStart("abc", "/settings")).toBe(
      "/login/start?provider=abc&next=%2Fsettings",
    );
  });

  test("uses one failure message and ignores an unknown error", () => {
    expect(signInError("denied")).toBe(signInError("unavailable"));
    expect(signInError("nope")).toBeNull();
    expect(signInError(null)).toBeNull();
  });
});

describe("provider settings", () => {
  test("a preset fills the addresses and leaves the secret blank", () => {
    const draft = applyPreset(github);
    expect(draft.protocol).toBe("oauth2");
    expect(draft.authorize_url).toContain("github.com");
    expect(draft.client_id).toBe("");
    expect(draft.client_secret).toBe("");
    expect(providerBody(applyPreset(google)).issuer_url).toBe("https://accounts.google.com");
    expect(providerBody(applyPreset(google)).client_secret).toBe("");
  });

  test("the last enabled provider cannot be turned off", () => {
    const only = [{ id: "workshop", enabled: true }];
    expect(turnOffLocked(only, "workshop")).toBe(true);
    const two = [
      { id: "workshop", enabled: true },
      { id: "github", enabled: false },
    ];
    expect(turnOffLocked(two, "workshop")).toBe(true);
    expect(turnOffLocked(two, "github")).toBe(false);
    two[1].enabled = true;
    expect(turnOffLocked(two, "workshop")).toBe(false);
  });
});
