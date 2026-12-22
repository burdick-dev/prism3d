import { afterEach, describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, waitFor, within } from "../../__tests__/as-admin";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { startAppearance } from "../../appearance";
import { Appearance } from "../appearance";
import { Settings } from "../settings";
import { SignInSettings } from "../sign-in/section";
import { httpsGuide, isOff, isOn, needPasskeys, unchanged, unread } from "../sign-in/sign-in";

const workshop = { id: "p1", name: "Workshop", protocol: "oidc" };
const forge = { id: "p2", name: "Forge", protocol: "oauth2" };

function settings({ required = false, passkeys = true, providers = [workshop] } = {}) {
  return fakeApi({
    "GET /api/sign-in-policy": { body: { required } },
    "GET /api/identity-providers": { body: providers },
    "GET /api/sign-in": { body: { passkeys, providers, setup: false } },
    "GET /api/people": { body: { you: null, people: [], invites: [] } },
    "GET /api/settings/home-assistant": { body: { url: null, token_saved: false } },
    "GET /api/ai/providers": { body: { providers: [], keeps_keys: true } },
  });
}

async function shown() {
  const user = userEvent.setup();
  render(<Settings />);
  await screen.findByRole("switch", { name: "Require sign-in" });
  return user;
}

describe("appearance settings", () => {
  afterEach(() => {
    localStorage.removeItem("prism3d.appearance");
    delete document.documentElement.dataset["colorScheme"];
  });

  test("applies a saved dark appearance before Settings is opened", () => {
    localStorage.setItem("prism3d.appearance", "dark");
    startAppearance();
    expect(document.documentElement.dataset["colorScheme"]).toBe("dark");
  });

  test("can change the current theme when the browser blocks storage", async () => {
    const original = Object.getOwnPropertyDescriptor(window, "localStorage");
    if (!original) throw new Error("The test browser has no localStorage property");
    Object.defineProperty(window, "localStorage", {
      get() {
        throw new DOMException("Storage is blocked", "SecurityError");
      },
    });
    try {
      startAppearance();
      render(<Appearance />);
      expect(screen.getByRole("radio", { name: "System", checked: true })).toBeTruthy();

      await userEvent.setup().click(screen.getByRole("radio", { name: "Dark" }));
      expect(screen.getByRole("radio", { name: "Dark", checked: true })).toBeTruthy();
      expect(document.documentElement.dataset["colorScheme"]).toBe("dark");
    } finally {
      Object.defineProperty(window, "localStorage", original);
    }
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
    await screen.findByRole("switch", { name: "Require sign-in" });
    await userEvent.setup().click(screen.getByRole("radio", { name: label, checked: false }));

    view.unmount();
    await shown();
    expect(screen.getByRole("radio", { name: label, checked: true })).toBeTruthy();
  });
});

describe("the sign-in settings", () => {
  test("say when they cannot be read", async () => {
    fakeApi({
      "GET /api/sign-in-policy": { status: 500 },
      "GET /api/people": { body: { you: null, people: [], invites: [] } },
      "GET /api/settings/home-assistant": { body: { url: null, token_saved: false } },
      "GET /api/ai/providers": { body: { providers: [], keeps_keys: true } },
    });
    render(<Settings />);
    expect((await screen.findByRole("alert")).textContent).toBe(unread);
  });

  test("say when the network drops while they are read", async () => {
    settings().route("GET /api/identity-providers", () => Promise.reject(new TypeError("dropped")));
    render(<SignInSettings />);
    expect((await screen.findByRole("alert")).textContent).toBe(unread);
  });

  test("send a signed-out caller to sign in", async () => {
    const api = fakeApi({
      "GET /api/sign-in-policy": { status: 401 },
      "GET /api/settings/home-assistant": { body: { url: null, token_saved: false } },
      "GET /api/ai/providers": { body: { providers: [], keeps_keys: true } },
    });
    render(<Settings />);
    await waitFor(() => expect(api.navigations()).toEqual(["/login?next=%2Fsettings"]));
  });

  test("left before they are read, send no one to sign in", async () => {
    let answer: (reply: { status: number }) => void = () => {};
    const api = settings();
    api.route("GET /api/sign-in-policy", () => new Promise((resolve) => (answer = resolve)));
    const view = render(<SignInSettings />);
    await waitFor(() => expect(api.sent("GET", "/api/sign-in-policy")).toHaveLength(1));
    view.unmount();
    answer({ status: 401 });
    // The read settles in a few turns of the microtask queue; no timer is involved.
    for (let turn = 0; turn < 20; turn++) await Promise.resolve();
    expect(api.navigations()).toEqual([]);
  });

  test("turn sign-in on and say what that means", async () => {
    const api = settings();
    api.route("POST /api/sign-in-policy", { status: 204 });
    const user = await shown();
    expect(screen.getByText(isOff)).toBeTruthy();
    await user.click(screen.getByRole("switch", { name: "Require sign-in" }));
    expect(await screen.findByRole("switch", { name: "Require sign-in", checked: true })).toBeTruthy();
    expect(screen.getByText(isOn)).toBeTruthy();
    expect(nth(api.sent("POST", "/api/sign-in-policy"), 0).body).toEqual({ required: true });
  });

  test("explain a refusal because the address has no passkeys", async () => {
    const api = settings();
    api.route("POST /api/sign-in-policy", { status: 409 });
    const user = await shown();
    await user.click(screen.getByRole("switch", { name: "Require sign-in" }));
    expect((await screen.findByRole("alert")).textContent).toBe(needPasskeys);
  });

  test("report a change that failed", async () => {
    const api = settings();
    api.route("POST /api/sign-in-policy", { status: 500 });
    const user = await shown();
    await user.click(screen.getByRole("switch", { name: "Require sign-in" }));
    expect((await screen.findByRole("alert")).textContent).toBe(unchanged);
  });

  test("report a change the network dropped", async () => {
    const api = settings();
    api.route("POST /api/sign-in-policy", () => Promise.reject(new TypeError("dropped")));
    const user = await shown();
    await user.click(screen.getByRole("switch", { name: "Require sign-in" }));
    expect((await screen.findByRole("alert")).textContent).toBe(unchanged);
    expect(screen.getByRole("switch", { name: "Require sign-in", checked: false })).toBeTruthy();
  });

  test("at an address without passkeys, cannot be turned on, say why, and link the guide", async () => {
    const api = settings({ passkeys: false });
    await shown();
    const toggle = screen.getByRole("switch", { name: "Require sign-in" }) as HTMLButtonElement;
    expect(toggle.disabled).toBe(true);
    expect(screen.getByText(needPasskeys)).toBeTruthy();
    const guide = screen.getByRole("link", { name: "Give the workshop an https address →" });
    expect(guide.getAttribute("href")).toBe(httpsGuide);
    expect(api.sent("POST", "/api/sign-in-policy")).toHaveLength(0);
  });

  test("at an address without passkeys, can still be turned off", async () => {
    const api = settings({ required: true, passkeys: false });
    api.route("POST /api/sign-in-policy", { status: 204 });
    const user = await shown();
    await user.click(screen.getByRole("switch", { name: "Require sign-in", checked: true }));
    expect(await screen.findByRole("switch", { name: "Require sign-in", checked: false })).toBeTruthy();
  });

  test("list each provider the deployment configured, with nothing to change", async () => {
    settings({ providers: [workshop, forge] });
    await shown();
    expect(screen.getByText("OIDC · from the deployment's configuration")).toBeTruthy();
    expect(screen.getByText("Forge")).toBeTruthy();
    expect(screen.getByText("OAuth · from the deployment's configuration")).toBeTruthy();
    expect(screen.getAllByRole("switch")).toHaveLength(1);
    expect(screen.queryByRole("button", { name: "Add provider" })).toBeNull();
  });
});
