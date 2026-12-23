import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import { fakeApi, resetFakeApi } from "../../../../../shared/web/__tests__/fake-api";
import type { SignInChoices } from "../flow";
import { mountSignIn } from "../mount";

afterEach(resetFakeApi);

const provider = { id: "workshop", name: "Workshop" };
const other = { id: "forge", name: "Forge" };
const choices = { passkeys: false, providers: [provider], setup: false } satisfies SignInChoices;

function open(query = "", options: Partial<SignInChoices> = {}, product?: "filament") {
  window.history.replaceState(null, "", `/login${query}`);
  const api = fakeApi({ "GET /api/sign-in": { body: { ...choices, ...options } } });
  const root = document.createElement("div");
  document.body.append(root);
  const element = mountSignIn(root, product);
  return { api, element };
}

function providerUrl(link: HTMLElement) {
  return new URL(link.getAttribute("href") ?? "", window.location.origin);
}

test.each([
  "/projects/library",
  "/projects/discover?source=old#result",
  "/projects/?source=old",
  "/library/discover",
  "/library/import?source=listing",
  "/workspace?add=clip",
  "/projects/workspace?from=bookmark",
])("a protected destination has a workshop fallback and preserves the exact return to %s", async (next) => {
  const { element } = open(`?next=${encodeURIComponent(next)}`, { providers: [provider, other] });
  const fallback = await screen.findByRole("link", { name: "Back to workshop" });
  expect(fallback.getAttribute("href")).toBe("/");
  const link = await screen.findByRole("link", { name: "Continue with Workshop" });
  expect(providerUrl(link).searchParams.get("next")).toBe(next);
  expect(element.shadowRoot).toBeNull();
});

test.each([
  { status: 503, body: null },
  { status: 200, body: { ...choices, providers: [{ id: "incomplete" }] } },
])("a failed or malformed choices response leaves navigation back but no partial form", async (reply) => {
  window.history.replaceState(null, "", "/login?next=/library");
  const api = fakeApi({ "GET /api/sign-in": reply });
  mountSignIn(document.body);
  expect((await screen.findByRole("alert")).dataset["error"]).toBe("choices-unavailable");
  expect(screen.getByRole("link", { name: "Back to workshop" }).getAttribute("href")).toBe("/");
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(api.navigations()).toEqual([]);
});

test("the only usable provider receives the requested return path without an intermediate form", async () => {
  const { api } = open("?next=%2Fsettings%3Fcategory%3Dfilament");
  await waitFor(() =>
    expect(api.navigations()).toEqual(["/login/start?provider=workshop&next=%2Fsettings%3Fcategory%3Dfilament"]),
  );
});

test.each([
  ["?error=denied", "denied", false],
  ["?error=unknown", "unknown", true],
  ["?error=code", "code", true],
  ["?error=name", "name", true],
  ["?stay", null, false],
  ["?error=unrecognized", null, false],
] as const)("keeps sign-in available with %s instead of retrying the provider", async (query, error, expanded) => {
  const { api } = open(query);
  await screen.findByRole("link", { name: "Continue with Workshop" });
  expect(screen.getByText("Have an invite code?").closest("details")?.open).toBe(expanded);
  expect(screen.queryByRole("alert")?.getAttribute("data-error") ?? null).toBe(error);
  expect(api.navigations()).toEqual([]);
});

test("offers a passkey before the configured providers, each with the requested return path", async () => {
  open("?next=/settings", { passkeys: true, providers: [provider, other] });
  const passkey = await screen.findByRole("button", { name: "Sign in with a passkey" });
  const links = screen.getAllByRole("link", { name: /Continue with/ });
  expect(links.map((link) => providerUrl(link).searchParams.get("provider"))).toEqual(["workshop", "forge"]);
  expect(links.map((link) => providerUrl(link).searchParams.get("next"))).toEqual(["/settings", "/settings"]);
  for (const link of links) {
    expect(passkey.compareDocumentPosition(link) & Node.DOCUMENT_POSITION_FOLLOWING).toBe(
      Node.DOCUMENT_POSITION_FOLLOWING,
    );
  }
});

test.each([
  [undefined, "Set up this workshop", "/library"],
  ["filament", "Set up Filament", "/library"],
] as const)(
  "uses the native provider setup form for %s without asking for a password",
  async (product, title, next) => {
    const { api } = open(`?next=${next}`, { setup: true }, product);
    await screen.findByRole("heading", { name: title });
    const setup = screen.getByRole("button", { name: "Set up with Workshop" });
    if (!(setup instanceof HTMLButtonElement) || !setup.form) throw new Error("Expected the provider setup form");
    const { form } = setup;
    expect(form.method).toBe("post");
    expect(form.getAttribute("action")).toBe("/login/join");
    expect([...new FormData(form).keys()]).toEqual(["next", "code", "name"]);
    expect(new FormData(form).get("next")).toBe(next);
    expect([setup.name, setup.value]).toEqual(["provider", "workshop"]);
    expect(within(form).getByRole("textbox", { name: "Setup code" })).toBeInstanceOf(HTMLInputElement);
    expect(within(form).getByRole("textbox", { name: "Your name" })).toBeInstanceOf(HTMLInputElement);
    expect(screen.queryByRole("button", { name: /passkey/ })).toBeNull();
    expect(Boolean(screen.queryByRole("link", { name: "Back to workshop" }))).toBe(product !== "filament");
    expect(fireEvent(form, new SubmitEvent("submit", { bubbles: true, cancelable: true, submitter: setup }))).toBe(
      true,
    );
    expect(api.navigations()).toEqual([]);
  },
);

test("when neither passkeys nor providers are available there is no sign-in or setup form", async () => {
  open("", { providers: [], setup: true });
  await screen.findByRole("heading", { name: "Set up this workshop" });
  expect(screen.queryByRole("button")).toBeNull();
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(screen.queryByRole("link")).toBeNull();
});

test("the canonical workshop address is offered instead of passkeys at an alternate address", async () => {
  const { api } = open("?next=%2Fsettings", {
    address: "http://localhost:8080",
    passkeys: true,
    setup: true,
  });
  const link = await screen.findByRole("link", { name: "Go to localhost:8080" });
  expect(link.getAttribute("href")).toBe("http://localhost:8080/login?next=%2Fsettings");
  expect(screen.queryByRole("button", { name: /passkey/ })).toBeNull();
  expect(screen.queryByRole("textbox", { name: "Setup code" })).toBeNull();
  expect(api.navigations()).toEqual([]);
});

test.each(["not an address", "http://localhost/"])(
  "%s does not redirect a visitor away from passkey sign-in",
  async (address) => {
    const { api } = open("", { address, passkeys: true, providers: [] });
    expect(await screen.findByRole("button", { name: "Sign in with a passkey" })).toBeInstanceOf(HTMLButtonElement);
    expect(api.navigations()).toEqual([]);
  },
);

test("a removed sign-in element cannot use late choices to send the browser to a provider", async () => {
  const pending = Promise.withResolvers<{ body: SignInChoices }>();
  const started = Promise.withResolvers<void>();
  const api = fakeApi({
    "GET /api/sign-in": () => {
      started.resolve();
      return pending.promise;
    },
  });
  const element = mountSignIn(document.body);
  await started.promise;
  element.remove();
  api.route("GET /api/sign-in", { body: { ...choices, passkeys: true, providers: [] } });
  document.body.append(element);
  pending.resolve({ body: choices });
  await screen.findByRole("button", { name: "Sign in with a passkey" });
  expect(screen.queryByRole("link", { name: "Continue with Workshop" })).toBeNull();
  expect(api.navigations()).toEqual([]);
});
