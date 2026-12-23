import { describe, expect, test } from "bun:test";
import { render, screen, waitFor } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { noPasskeys, signInError } from "../flow";
import { SignIn } from "../sign-in";

/** The sign-in choices at an address without passkeys, so only providers are offered. */
function choices(providers: { id: string; name: string }[], setup = false) {
  return fakeApi({ "GET /api/sign-in": { body: { passkeys: false, providers, setup } } });
}

describe("sign-in for personal projects", () => {
  test.each([
    ["/projects/library", "Library"],
    ["/library/discover", "Library"],
    ["/library/import?source=listing", "Library"],
    ["/workspace?add=clip", "Workspace"],
    ["/projects/workspace?from=bookmark", "Workspace"],
  ])("explains why %s requires a profile and keeps the destination", async (next, destination) => {
    window.history.replaceState(null, "", `/login?next=${encodeURIComponent(next)}`);
    choices([
      { id: "p1", name: "Workshop" },
      { id: "p2", name: "Other" },
    ]);
    render(<SignIn />);
    expect(screen.getByText(`${destination} requires sign-in`, { exact: false })).toBeTruthy();
    const provider = await screen.findByRole("link", { name: "Continue with Workshop" });
    expect(new URL((provider as HTMLAnchorElement).href).searchParams.get("next")).toBe(next);
  });

  test("a failed sign-in request still explains the Library requirement and offers a way back", async () => {
    window.history.replaceState(null, "", "/login?next=/library");
    fakeApi({ "GET /api/sign-in": { status: 500 } });
    render(<SignIn />);
    await screen.findByRole("alert");
    expect(screen.getByText(/Library requires sign-in/)).toBeTruthy();
    expect(screen.getByRole("link", { name: "Back to workshop" }).getAttribute("href")).toBe("/");
  });
});

describe("the sign-in page", () => {
  test("goes straight to the only provider and keeps the return path", async () => {
    window.history.replaceState(null, "", "/login?next=/settings");
    const api = choices([{ id: "p1", name: "Workshop" }]);
    render(<SignIn />);
    await waitFor(() => expect(api.navigations()).toEqual(["/login/start?provider=p1&next=%2Fsettings"]));
  });

  test("lists every provider as a link that keeps the return path, and asks for no password", async () => {
    window.history.replaceState(null, "", "/login?next=/settings");
    choices([
      { id: "google", name: "Google" },
      { id: "workshop", name: "Workshop" },
    ]);
    render(<SignIn />);
    const google = await screen.findByRole("link", { name: "Continue with Google" });
    expect(google.getAttribute("href")).toBe("/login/start?provider=google&next=%2Fsettings");
    expect(screen.getByRole("link", { name: "Continue with Workshop" })).toBeTruthy();
    expect(document.querySelector('input[type="password"]')).toBeNull();
    // Without passkeys here, the page asks only for an account, and says why.
    expect(screen.getByText(/^Use an account this workshop already accepts/)).toBeTruthy();
    expect(screen.queryByText(/requires sign-in/)).toBeNull();
    expect(screen.getByText(noPasskeys)).toBeTruthy();
    // The invite form stays folded away until someone opens it.
    expect(screen.getByText("Have an invite code?").closest("details")?.open).toBe(false);
  });

  test("after a failed sign-in, explains it and lists the provider instead of retrying", async () => {
    window.history.replaceState(null, "", "/login?error=denied");
    const api = choices([{ id: "p1", name: "Workshop" }]);
    render(<SignIn />);
    expect(await screen.findByRole("link", { name: "Continue with Workshop" })).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toBe(signInError("denied") ?? "");
    expect(screen.getByRole("alert").getAttribute("data-error")).toBe("denied");
    expect(api.navigations()).toEqual([]);
  });

  test("while setup is due at an address without passkeys, says why only an account is asked for", async () => {
    choices([{ id: "p1", name: "Workshop" }], true);
    render(<SignIn />);
    expect(await screen.findByText(noPasskeys)).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Set up this workshop" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /passkey/ })).toBeNull();
  });

  test("offers a passkey first, as the main way in, beside each provider", async () => {
    fakeApi({
      "GET /api/sign-in": { body: { passkeys: true, providers: [{ id: "p1", name: "Workshop" }], setup: false } },
    });
    render(<SignIn />);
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
    render(<SignIn />);
    expect(await screen.findByText(/Passkeys need this workshop at an https address/)).toBeTruthy();
  });

  test("says when the providers cannot be read", async () => {
    fakeApi({ "GET /api/sign-in": { status: 500 } });
    render(<SignIn />);
    expect((await screen.findByRole("alert")).textContent).toBe("The ways to sign in could not be read.");
  });

  test("asks the first person for the setup code and a name, and joins with the provider pressed", async () => {
    window.history.replaceState(null, "", "/login?next=/settings");
    const api = choices([{ id: "p1", name: "Workshop" }], true);
    render(<SignIn />);
    expect(await screen.findByRole("heading", { name: "Set up this workshop" })).toBeTruthy();
    expect(api.navigations()).toEqual([]);
    expect(screen.queryByRole("link", { name: "Continue with Workshop" })).toBeNull();
    const code = screen.getByRole("textbox", { name: "Setup code" }) as HTMLInputElement;
    const form = code.form as HTMLFormElement;
    expect(form.method).toBe("post");
    expect(form.getAttribute("action")).toBe("/login/join");
    expect((form.elements.namedItem("next") as HTMLInputElement).value).toBe("/settings");
    expect(screen.getByRole("textbox", { name: "Your name" })).toBeTruthy();
    const join = screen.getByRole("button", { name: "Set up with Workshop" }) as HTMLButtonElement;
    expect([join.name, join.value]).toEqual(["provider", "p1"]);
  });

  test("after an account the workshop does not know, explains it and opens the invite form", async () => {
    window.history.replaceState(null, "", "/login?error=unknown");
    const api = choices([{ id: "p1", name: "Workshop" }]);
    render(<SignIn />);
    const join = await screen.findByRole("button", { name: "Join with Workshop" });
    expect(join.closest("details")?.open).toBe(true);
    expect(screen.getByRole("alert").textContent).toBe(signInError("unknown") ?? "");
    expect(screen.getByRole("alert").getAttribute("data-error")).toBe("unknown");
    expect(screen.getByRole("textbox", { name: "Invite code" })).toBeTruthy();
    expect(api.navigations()).toEqual([]);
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
    render(<SignIn />);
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
    render(<SignIn />);
    expect(await screen.findByRole("button", { name: "Sign in with a passkey" })).toBeTruthy();
  });

  test("at the workshop's address, offers its ways in", async () => {
    fakeApi({
      "GET /api/sign-in": { body: { address: "http://localhost/", passkeys: true, providers: [], setup: false } },
    });
    render(<SignIn />);
    expect(await screen.findByRole("button", { name: "Sign in with a passkey" })).toBeTruthy();
  });
});
