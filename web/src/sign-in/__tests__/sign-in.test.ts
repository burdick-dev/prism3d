import { afterEach, describe, expect, test } from "bun:test";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import { fakeApi } from "../../__tests__/fake-api";
import { noPasskeys } from "../flow";
import { asButton, asInput, mount, unmount } from "./mount";

afterEach(unmount);

/** The sign-in choices at an address without passkeys, so only providers are offered. */
function choices(providers: { id: string; name: string }[], setup = false) {
  return fakeApi({ "GET /api/sign-in": { body: { passkeys: false, providers, setup } } });
}

describe("sign-in for personal projects", () => {
  test.each([
    ["/projects/library", /^Library requires sign-in/],
    ["/projects/discover?source=old#result", /^Library requires sign-in/],
    ["/projects/?source=old", /^Library requires sign-in/],
    ["/library/discover", /^Library requires sign-in/],
    ["/library/import?source=listing", /^Library requires sign-in/],
    ["/workspace?add=clip", /^Workspace requires sign-in/],
    ["/projects/workspace?from=bookmark", /^Workspace requires sign-in/],
  ] as const)("explains why %s requires a profile and keeps the destination", async (next, explanation) => {
    window.history.replaceState(null, "", `/login?next=${encodeURIComponent(next)}`);
    choices([
      { id: "p1", name: "Workshop" },
      { id: "p2", name: "Other" },
    ]);
    expect(mount().shadowRoot).toBeNull();
    expect(await screen.findByText(explanation)).toBeTruthy();
    const provider = await screen.findByRole("link", { name: "Continue with Workshop" });
    expect(new URL(provider.getAttribute("href") ?? "", window.location.origin).searchParams.get("next")).toBe(next);
  });

  test("a failed sign-in request still explains the Library requirement and offers a way back", async () => {
    window.history.replaceState(null, "", "/login?next=/library");
    fakeApi({ "GET /api/sign-in": { status: 500 } });
    mount();
    await screen.findByRole("alert");
    expect(screen.getByText(/Library requires sign-in/)).toBeTruthy();
    expect(screen.getByRole("link", { name: "Back to workshop" }).getAttribute("href")).toBe("/");
  });
});

describe("sign-in choices", () => {
  test("goes straight to the only provider and keeps the return path", async () => {
    window.history.replaceState(null, "", "/login?next=/settings");
    const api = choices([{ id: "p1", name: "Workshop" }]);
    mount();
    await waitFor(() => expect(api.navigations()).toEqual(["/login/start?provider=p1&next=%2Fsettings"]));
  });

  test("lists every provider as a link that keeps the return path, and asks for no password", async () => {
    window.history.replaceState(null, "", "/login?next=/settings");
    choices([
      { id: "google", name: "Google" },
      { id: "workshop", name: "Workshop" },
    ]);
    mount();
    const google = await screen.findByRole("link", { name: "Continue with Google" });
    expect(google.getAttribute("href")).toBe("/login/start?provider=google&next=%2Fsettings");
    expect(screen.getByRole("link", { name: "Continue with Workshop" })).toBeTruthy();
    expect(screen.getByText(/^Use an account this workshop already accepts/)).toBeTruthy();
    expect(screen.queryByText(/requires sign-in/)).toBeNull();
    expect(screen.getByText(noPasskeys)).toBeTruthy();
    const disclosure = screen.getByText("Have an invite code?").closest("details");
    expect(disclosure?.open).toBe(false);
    fireEvent.click(screen.getByText("Have an invite code?"));
    const form = asButton(screen.getByRole("button", { name: "Join with Google" })).form;
    expect(
      form &&
        Array.from(form.elements).some((element) => element instanceof HTMLInputElement && element.type === "password"),
    ).toBe(false);
  });

  test("after a failed sign-in, explains it and lists the provider instead of retrying", async () => {
    window.history.replaceState(null, "", "/login?error=denied");
    const api = choices([{ id: "p1", name: "Workshop" }]);
    mount();
    await screen.findByRole("link", { name: "Continue with Workshop" });
    expect(screen.getByRole("alert").getAttribute("data-error")).toBe("denied");
    expect(api.navigations()).toEqual([]);
  });

  test("while setup is due at an address without passkeys, says why only an account is asked for", async () => {
    choices([{ id: "p1", name: "Workshop" }], true);
    mount();
    expect(await screen.findByText(noPasskeys)).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Set up this workshop" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /passkey/ })).toBeNull();
  });

  test("offers a passkey first, as the main way in, beside each provider", async () => {
    fakeApi({
      "GET /api/sign-in": { body: { passkeys: true, providers: [{ id: "p1", name: "Workshop" }], setup: false } },
    });
    mount();
    const passkey = await screen.findByRole("button", { name: "Sign in with a passkey" });
    const provider = screen.getByRole("link", { name: "Continue with Workshop" });
    expect(passkey.classList.contains("primary")).toBe(true);
    expect(provider.classList.contains("primary")).toBe(false);
    expect(passkey.compareDocumentPosition(provider) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(screen.getByText(/^Use a passkey or an account/)).toBeTruthy();
    expect(screen.queryByText(noPasskeys)).toBeNull();
  });

  test("without passkeys or a provider, says what passkeys need", async () => {
    choices([]);
    mount();
    expect(await screen.findByText(/Passkeys need this workshop at an https address/)).toBeTruthy();
    expect(screen.queryByRole("textbox")).toBeNull();
  });

  test("says when the providers cannot be read", async () => {
    fakeApi({ "GET /api/sign-in": { status: 500 } });
    mount();
    expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("choices-unavailable");
  });
});

describe("sign-in forms and recovery from errors", () => {
  test("asks the first person for the setup code and a name, and joins with the provider pressed", async () => {
    window.history.replaceState(null, "", "/login?next=/settings");
    const api = choices([{ id: "p1", name: "Workshop" }], true);
    mount();
    await screen.findByRole("heading", { name: "Set up this workshop" });
    expect(api.navigations()).toEqual([]);
    expect(screen.queryByRole("link", { name: "Continue with Workshop" })).toBeNull();
    const code = asInput(screen.getByRole("textbox", { name: "Setup code" }));
    const form = code.form;
    if (!form) throw new Error("Expected a setup form");
    expect(form.method).toBe("post");
    expect(form.getAttribute("action")).toBe("/login/join");
    const next = form.elements.namedItem("next");
    expect(next instanceof HTMLInputElement && next.value).toBe("/settings");
    const join = asButton(screen.getByRole("button", { name: "Set up with Workshop" }));
    expect([join.name, join.value]).toEqual(["provider", "p1"]);
    fireEvent.change(code, { target: { value: "7KQM-2RX9" } });
    fireEvent.change(screen.getByRole("textbox", { name: "Your name" }), { target: { value: "Ada" } });
    // A provider keeps the browser's native form submission rather than starting a passkey.
    expect(fireEvent(form, new SubmitEvent("submit", { bubbles: true, cancelable: true, submitter: join }))).toBe(true);
    expect(api.sent("POST", "/login/passkey/join/options")).toEqual([]);
  });

  test.each(["unknown", "code", "name"])("explains %s and opens the invite form without retrying", async (error) => {
    window.history.replaceState(null, "", `/login?error=${error}`);
    const api = choices([{ id: "p1", name: "Workshop" }]);
    mount();
    const join = await screen.findByRole("button", { name: "Join with Workshop" });
    expect(join.closest("details")?.open).toBe(true);
    expect(screen.getByRole("alert").getAttribute("data-error")).toBe(error);
    expect(screen.getByRole("textbox", { name: "Invite code" })).toBeTruthy();
    expect(api.navigations()).toEqual([]);
  });

  test.each(["stay", "error=unrecognized"])("keeps the page before a lone provider with ?%s", async (query) => {
    window.history.replaceState(null, "", `/login?${query}`);
    const api = choices([{ id: "p1", name: "Workshop" }]);
    mount();
    await screen.findByRole("link", { name: "Continue with Workshop" });
    expect(screen.queryByRole("alert")).toBeNull();
    expect(api.navigations()).toEqual([]);
  });

  test("a removed sign-in element cannot use late choices to send the browser to a provider", async () => {
    const reply = Promise.withResolvers<{ body: unknown }>();
    const api = fakeApi({ "GET /api/sign-in": () => reply.promise });
    const element = mount();
    await screen.findByRole("heading", { name: "Sign in" });
    expect(screen.queryByRole("button", { name: "Sign in with a passkey" })).toBeNull();
    element.remove();

    window.history.replaceState(null, "", "/login?stay&next=%2Fsettings");
    api.route("GET /api/sign-in", { body: { passkeys: true, setup: false, providers: [] } });
    document.body.append(element);
    reply.resolve({ body: { passkeys: false, setup: false, providers: [{ id: "old", name: "Old provider" }] } });
    await screen.findByRole("button", { name: "Sign in with a passkey" });
    expect(screen.queryByRole("link", { name: "Continue with Old provider" })).toBeNull();
    expect(api.navigations()).toEqual([]);
  });

  test("malformed choices show an error rather than a partial form", async () => {
    fakeApi({ "GET /api/sign-in": { body: { passkeys: false, providers: [{ id: "p1" }], setup: true } } });
    mount();
    expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("choices-unavailable");
    expect(screen.queryByRole("textbox", { name: "Setup code" })).toBeNull();
  });

  test("standalone Filament uses the same setup form with its own product and no Projects prompt", async () => {
    window.history.replaceState(null, "", "/login?next=/library");
    choices([{ id: "p1", name: "Workshop" }], true);
    mount("filament");
    await screen.findByRole("heading", { name: "Set up Filament" });
    expect(screen.getByRole("textbox", { name: "Setup code" })).toBeTruthy();
    expect(screen.queryByRole("link", { name: "Back to workshop" })).toBeNull();
  });
});

describe("the workshop's address", () => {
  test("opened away from the workshop's address, sends the person there instead of offering a passkey", async () => {
    window.history.replaceState(null, "", "/login?next=%2Fsettings");
    fakeApi({
      "GET /api/sign-in": {
        body: {
          address: "http://localhost:8080",
          passkeys: true,
          providers: [{ id: "p1", name: "Workshop" }],
          setup: true,
        },
      },
    });
    mount();
    expect(await screen.findByRole("heading", { name: "Open the workshop at localhost:8080" })).toBeTruthy();
    const go = screen.getByRole("link", { name: "Go to localhost:8080" });
    expect(go.getAttribute("href")).toBe("http://localhost:8080/login?next=%2Fsettings");
    expect(screen.queryByRole("button", { name: /passkey/ })).toBeNull();
    expect(screen.queryByRole("textbox", { name: "Setup code" })).toBeNull();
  });

  test("with an address it cannot read, offers its ways in rather than send anyone nowhere", async () => {
    fakeApi({
      "GET /api/sign-in": { body: { address: "not an address", passkeys: true, providers: [], setup: false } },
    });
    mount();
    expect(await screen.findByRole("button", { name: "Sign in with a passkey" })).toBeTruthy();
  });

  test("at the workshop's address, offers its ways in", async () => {
    fakeApi({
      "GET /api/sign-in": { body: { address: "http://localhost/", passkeys: true, providers: [], setup: false } },
    });
    mount();
    expect(await screen.findByRole("button", { name: "Sign in with a passkey" })).toBeTruthy();
  });
});
