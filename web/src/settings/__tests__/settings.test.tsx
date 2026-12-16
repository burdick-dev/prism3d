import { afterEach, describe, expect, test } from "bun:test";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { description } from "../../__tests__/a11y";
import { fakeApi } from "../../__tests__/fake-api";
import { startAppearance } from "../../appearance";
import { lastOne, lost, needPasskeys, rejected, unchanged, unread } from "../providers/providers";
import { Settings } from "../settings";

const github = {
  name: "GitHub",
  protocol: "oauth2",
  issuer_url: null,
  authorize_url: "https://github.com/login/oauth/authorize",
  token_url: "https://github.com/login/oauth/access_token",
  user_url: "https://api.github.com/user",
  scope: "read:user",
  response_mode: "query",
};

const google = {
  name: "Google",
  protocol: "oidc",
  issuer_url: "https://accounts.google.com",
  authorize_url: null,
  token_url: null,
  user_url: null,
  scope: "openid profile email",
  response_mode: "query",
};

const workshop = {
  id: "p1",
  name: "Workshop",
  protocol: "oidc",
  enabled: true,
  issuer_url: "https://idp.example",
  authorize_url: null,
  token_url: null,
  user_url: null,
  scope: null,
  response_mode: "query",
  client_id: "client-id-should-not-show",
};

function settings({ required = false, providers = [workshop] } = {}) {
  return fakeApi({
    "GET /api/sign-in-policy": { body: { required } },
    "GET /api/identity-providers": { body: providers },
    "GET /api/identity-presets": { body: [google, github] },
    "GET /api/people": { body: { you: null, people: [], invites: [] } },
    "GET /api/settings/home-assistant": { body: { url: null, token_saved: false } },
  });
}

async function shown() {
  const user = userEvent.setup();
  render(<Settings />);
  await screen.findByText("Workshop");
  return user;
}

describe("appearance settings", () => {
  afterEach(() => {
    localStorage.removeItem("prism3d.appearance");
    delete document.documentElement.dataset.colorScheme;
  });

  test("applies a saved dark appearance before Settings is opened", () => {
    localStorage.setItem("prism3d.appearance", "dark");
    startAppearance();
    expect(document.documentElement.dataset.colorScheme).toBe("dark");
  });

  test.each([null, "unknown"])("defaults to System with saved preference %s", async (saved) => {
    if (saved !== null) localStorage.setItem("prism3d.appearance", saved);
    settings();
    await shown();
    const theme = within(screen.getByRole("radiogroup", { name: "Theme" }));
    expect(theme.getByRole("radio", { name: "Light", checked: false })).toBeTruthy();
    expect(theme.getByRole("radio", { name: "Dark", checked: false })).toBeTruthy();
    expect(theme.getByRole("radio", { name: "System", checked: true })).toBeTruthy();
  });

  test.each([
    ["Light", "light"],
    ["Dark", "dark"],
    ["System", "system"],
  ])("remembers %s after reopening Settings", async (label, value) => {
    localStorage.setItem("prism3d.appearance", value === "dark" ? "light" : "dark");
    settings();
    const view = render(<Settings />);
    await screen.findByText("Workshop");
    await userEvent.setup().click(screen.getByRole("radio", { name: label, checked: false }));

    view.unmount();
    await shown();
    expect(screen.getByRole("radio", { name: label, checked: true })).toBeTruthy();
  });
});

describe("the sign-in settings", () => {
  test("say when the providers cannot be read", async () => {
    fakeApi({
      "GET /api/sign-in-policy": { status: 500 },
      "GET /api/people": { body: { you: null, people: [], invites: [] } },
      "GET /api/settings/home-assistant": { body: { url: null, token_saved: false } },
    });
    render(<Settings />);
    expect((await screen.findByRole("alert")).textContent).toBe(unread);
  });

  test("send a signed-out caller to sign in", async () => {
    const api = fakeApi({
      "GET /api/sign-in-policy": { status: 401 },
      "GET /api/settings/home-assistant": { body: { url: null, token_saved: false } },
    });
    render(<Settings />);
    await waitFor(() => expect(api.navigations()).toEqual(["/login?next=%2Fsettings"]));
  });

  test("turn sign-in on, and explain when the address has no passkeys", async () => {
    const api = settings();
    api.route("POST /api/sign-in-policy", { status: 409 });
    const user = await shown();
    await user.click(screen.getByRole("switch", { name: "Require sign-in" }));
    expect((await screen.findByRole("alert")).textContent).toBe(needPasskeys);
    expect(api.sent("POST", "/api/sign-in-policy")[0].body).toEqual({ required: true });
  });

  test("turn sign-in on when a provider is enabled", async () => {
    const api = settings();
    api.route("POST /api/sign-in-policy", { status: 204 });
    const user = await shown();
    const toggle = screen.getByRole("switch", { name: "Require sign-in" });
    await user.click(toggle);
    expect(await screen.findByRole("switch", { name: "Require sign-in", checked: true })).toBeTruthy();
  });

  test("show each provider's name but never its client ID", async () => {
    settings();
    await shown();
    expect(screen.getByRole("switch", { name: "Workshop" })).toBeTruthy();
    expect(screen.queryByText(/client-id-should-not-show/)).toBeNull();
  });

  test("keep the last provider on while sign-in is required", async () => {
    settings({ required: true });
    await shown();
    const provider = screen.getByRole("switch", { name: "Workshop" }) as HTMLButtonElement;
    expect(provider.disabled).toBe(true);
    expect(screen.getByText(/this stays on/)).toBeTruthy();
  });

  test("turn a provider off, reload, and report a refusal", async () => {
    const second = { ...workshop, id: "p2", name: "Spare" };
    const api = settings({ required: true, providers: [workshop, second] });
    api.route("POST /api/identity-providers/p2", { status: 409 });
    const user = await shown();
    await user.click(screen.getByRole("switch", { name: "Spare" }));
    expect((await screen.findByRole("alert")).textContent).toBe(lastOne);
    expect(api.sent("POST", "/api/identity-providers/p2")[0].body).toEqual({ enabled: false });
  });

  test("report a provider change that failed", async () => {
    const api = settings();
    api.route("POST /api/identity-providers/p1", { status: 500 });
    const user = await shown();
    await user.click(screen.getByRole("switch", { name: "Workshop" }));
    expect((await screen.findByRole("alert")).textContent).toBe(unchanged);
  });
});

describe("adding a provider", () => {
  async function addGoogle(user: ReturnType<typeof userEvent.setup>) {
    await user.click(screen.getByRole("button", { name: "Add provider" }));
    await user.click(screen.getByRole("button", { name: "Google" }));
    await user.type(screen.getByLabelText("Client ID"), "google-client");
    await user.type(screen.getByLabelText("Client secret"), "google-secret");
  }

  test("a preset fills the addresses, and the saved provider is listed", async () => {
    const api = settings();
    api.route("POST /api/identity-providers", { status: 201, body: { id: "p3" } });
    const user = await shown();
    await addGoogle(user);
    expect((screen.getByLabelText("Issuer") as HTMLInputElement).value).toBe("https://accounts.google.com");
    expect(screen.getByRole("button", { name: "Google", pressed: true })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Save provider" }));
    await screen.findByRole("switch", { name: "Require sign-in" });
    expect(api.sent("POST", "/api/identity-providers")[0].body).toMatchObject({
      name: "Google",
      issuer_url: "https://accounts.google.com",
      client_id: "google-client",
      client_secret: "google-secret",
    });
  });

  test("an OAuth preset asks for its three addresses instead of an issuer", async () => {
    settings();
    const user = await shown();
    await user.click(screen.getByRole("button", { name: "Add provider" }));
    await user.click(screen.getByRole("button", { name: "GitHub" }));
    expect((screen.getByLabelText("Authorize") as HTMLInputElement).value).toBe(github.authorize_url);
    expect(screen.getByLabelText("Token")).toBeTruthy();
    expect(screen.getByLabelText("User")).toBeTruthy();
    expect(screen.queryByLabelText("Issuer")).toBeNull();
  });

  test("the secret is masked and described as not shown again", async () => {
    settings();
    const user = await shown();
    await user.click(screen.getByRole("button", { name: "Add provider" }));
    const secret = screen.getByLabelText("Client secret") as HTMLInputElement;
    expect(secret.type).toBe("password");
    expect(description(secret)).toBe("Not shown again after it is saved.");
  });

  test("a refused provider keeps the form open", async () => {
    const api = settings();
    api.route("POST /api/identity-providers", { status: 400 });
    const user = await shown();
    await addGoogle(user);
    await user.click(screen.getByRole("button", { name: "Save provider" }));
    expect((await screen.findByRole("alert")).textContent).toBe(rejected);
  });

  test("a lost connection is reported", async () => {
    const api = settings();
    api.route("POST /api/identity-providers", () => {
      throw new Error("offline");
    });
    const user = await shown();
    await addGoogle(user);
    await user.click(screen.getByRole("button", { name: "Save provider" }));
    expect((await screen.findByRole("alert")).textContent).toBe(lost);
  });

  test("cancel forgets the draft, including the secret", async () => {
    settings();
    const user = await shown();
    await addGoogle(user);
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    await user.click(await screen.findByRole("button", { name: "Add provider" }));
    expect((screen.getByLabelText("Client secret") as HTMLInputElement).value).toBe("");
  });
});
