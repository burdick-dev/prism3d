import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import { fakeApi, resetFakeApi } from "../../../../../shared/web/__tests__/fake-api";
import { Ceremony } from "../ceremony";
import { mountSignIn } from "../mount";

afterEach(resetFakeApi);

function open(setup = false) {
  const api = fakeApi({
    "GET /api/sign-in": { body: { passkeys: true, providers: [], setup } },
  });
  mountSignIn(document.body);
  return api;
}

test.each([
  { label: "Setup code", submit: "Set up with a passkey", kind: "join", setup: true, disclosure: null },
  {
    label: "Invite code",
    submit: "Join with a passkey",
    kind: "join",
    setup: false,
    disclosure: "Have an invite code?",
  },
  {
    label: "Device or recovery code",
    submit: "Add a passkey",
    kind: "add",
    setup: false,
    disclosure: "Adding a device?",
  },
])(
  "$label refuses an unusable code before completing a ceremony",
  async ({ label, submit, kind, setup, disclosure }) => {
    const api = open(setup);
    const path = `/login/passkey/${kind}`;
    api.route(`POST ${path}/options`, { status: 409, body: { error: "code" } });
    if (disclosure) {
      const summary = await screen.findByText(disclosure);
      expect(summary.closest("details")?.open).toBe(false);
      fireEvent.click(summary);
    }
    fireEvent.input(await screen.findByRole("textbox", { name: label }), { target: { value: "OLD" } });
    if (kind === "join")
      fireEvent.input(screen.getByRole("textbox", { name: "Your name" }), { target: { value: "Ada" } });
    fireEvent.click(screen.getByRole("button", { name: submit }));
    expect((await screen.findByRole("alert")).dataset["error"]).toBe("code");
    expect(api.sent("POST", `${path}/options`).map(({ body }) => body)).toEqual([
      kind === "join" ? { code: "OLD", name: "Ada" } : { code: "OLD" },
    ]);
    expect(api.sent("POST", path)).toEqual([]);
    expect(api.navigations()).toEqual([]);
  },
);

test("adding a device is not available without passkeys", async () => {
  window.history.replaceState(null, "", "/login?stay");
  fakeApi({ "GET /api/sign-in": { body: { passkeys: false, providers: [{ id: "one", name: "One" }], setup: false } } });
  mountSignIn(document.body);
  await screen.findByRole("link", { name: "Continue with One" });
  expect(screen.queryByText("Adding a device?")).toBeNull();
  expect(screen.queryByRole("textbox", { name: "Device or recovery code" })).toBeNull();
});

test("a pending sign-in cannot be submitted again and an unusable options reply permits retry", async () => {
  const pending = Promise.withResolvers<{ body: object }>();
  const api = open();
  api.route("POST /login/passkey/options", () => pending.promise);
  const button = await screen.findByRole<HTMLButtonElement>("button", { name: "Sign in with a passkey" });
  fireEvent.click(button);
  fireEvent.click(button);
  await waitFor(() => expect(button.disabled).toBe(true));
  expect(api.sent("POST", "/login/passkey/options").map(({ body }) => body)).toEqual([{}]);
  pending.resolve({ body: {} });
  expect((await screen.findByRole("alert")).dataset["error"]).toBe("unavailable");
  expect(button.disabled).toBe(false);
  api.route("POST /login/passkey/options", { status: 403, body: { error: "cancelled" } });
  fireEvent.click(button);
  await waitFor(() => expect(screen.getByRole("alert").dataset["error"]).toBe("cancelled"));
  expect(api.navigations()).toEqual([]);
});

test("a completed ceremony keeps the same origin, query and fragment unless the page left", async () => {
  const api = fakeApi();
  const lifecycle = new EventTarget();
  const ceremony = new Ceremony({
    addController: (controller) => lifecycle.addEventListener("disconnect", () => controller.hostDisconnected?.()),
    removeController() {},
    requestUpdate() {},
    updateComplete: Promise.resolve(true),
  });
  const next = "/filament/spools/K7Q2M?from=label#history";
  const complete = () => Promise.resolve({ kind: "signed-in" as const });
  await ceremony.run(next, complete);
  const destinations = [`${window.location.origin}${next}`];
  expect(api.navigations()).toEqual(destinations);

  lifecycle.dispatchEvent(new Event("disconnect"));
  const attempt = ceremony.run(next, complete);
  lifecycle.dispatchEvent(new Event("disconnect"));
  await attempt;
  expect(api.navigations()).toEqual(destinations);
});
