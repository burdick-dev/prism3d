import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { AddProvider } from "./add-provider";
import { ProviderList } from "./provider-list";
import {
  applyPreset,
  blankDraft,
  clearedDraft,
  type Preset,
  type Provider,
  providerBody,
  saveResult,
  toggleResult,
  turnOffLocked,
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
    expect(toggleResult(409)).toEqual({ kind: "conflict" });
    expect(toggleResult(500)).toEqual({ kind: "failed" });
    expect(toggleResult(null)).toEqual({ kind: "failed" });
  });
});

describe("settings screen", () => {
  test("the provider row shows the name and not the saved client id", () => {
    const html = renderToStaticMarkup(
      <ProviderList
        providers={[provider()]}
        required
        notice={null}
        error={null}
        onAdd={() => {}}
        onRequire={() => {}}
        onToggle={() => {}}
      />,
    );
    expect(html).toContain("Workshop");
    expect(html).toContain("Sign-in is required, so this stays on");
    expect(html).toContain("disabled");
    expect(html).not.toContain("client-id-should-not-show");
    expect(html).not.toContain("client_secret");
  });

  test("a second provider can be turned off", () => {
    const html = renderToStaticMarkup(
      <ProviderList
        providers={[
          provider(),
          provider({ id: "github", name: "GitHub", protocol: "oauth2", client_id: "other-client" }),
        ]}
        required
        notice={null}
        error={null}
        onAdd={() => {}}
        onRequire={() => {}}
        onToggle={() => {}}
      />,
    );
    expect(html).toContain("Require sign-in");
    expect(html).not.toContain("disabled");
    expect(html).not.toContain("stays on");
    expect(html).not.toContain("other-client");
  });

  test("an oauth preset shows its addresses and the secret stays a password", () => {
    const html = renderToStaticMarkup(
      <AddProvider
        presets={[google, github]}
        selected="GitHub"
        draft={applyPreset(github)}
        notice={null}
        onSelect={() => {}}
        onChange={() => {}}
        onCancel={() => {}}
        onSubmit={(event) => event.preventDefault()}
      />,
    );
    expect(html).toContain("https://github.com/login/oauth/authorize");
    expect(html).toContain("Authorize");
    expect(html).not.toContain(">Issuer<");
    expect(html).toContain('type="password"');
    expect(html).toContain("Not shown again after it is saved.");
  });

  test("an oidc preset shows the issuer and not the oauth addresses", () => {
    const html = renderToStaticMarkup(
      <AddProvider
        presets={[google, github]}
        selected="Google"
        draft={{ ...applyPreset(google), client_secret: "" }}
        notice={null}
        onSelect={() => {}}
        onChange={() => {}}
        onCancel={() => {}}
        onSubmit={(event) => event.preventDefault()}
      />,
    );
    expect(html).toContain("https://accounts.google.com");
    expect(html).toContain("Issuer");
    expect(html).not.toContain("Authorize");
    expect(blankDraft().client_secret).toBe("");
  });
});
