import { afterEach, expect, test } from "bun:test";
import type { FetchApi } from "@prism3d/shared/runtime";
import { fireEvent, waitFor } from "@testing-library/dom";
import type { SectionContext } from "../../../../../../../shared/web/src/settings";
import { SettingsSignIn } from "../sign-in";
import { cleanup, place, screen, settings, signInReturn, status } from "./fixture";

afterEach(cleanup);

function mount(context: SectionContext) {
  const element = document.createElement("settings-sign-in");
  if (!(element instanceof SettingsSignIn)) throw new Error("Sign-in is not registered");
  element.settings = context;
  return place(element);
}

function workshop(passkeys: boolean, save: FetchApi = async () => status(500)): FetchApi {
  return async (url, init) => {
    if (url === "/api/sign-in-policy")
      return init.method === "POST" ? save(url, init) : Response.json({ required: false });
    if (url === "/api/identity-providers") return Response.json([{ id: "example", name: "Sandbox", protocol: "oidc" }]);
    if (url === "/api/sign-in") return Response.json({ passkeys });
    return status(404);
  };
}

const requireSignIn = { name: "Require sign-in" };

test("enables standalone policy for API clients only after the switch succeeds", async () => {
  let posted: unknown;
  let current = "";
  const saved = Promise.withResolvers<Response>();
  const fetch = workshop(true, async (_url, init) => {
    if (typeof init.body === "string") posted = JSON.parse(init.body);
    return saved.promise;
  });
  mount(
    settings(fetch, {
      standaloneFilament: true,
      reportPolicy: (policy) => {
        current = policy;
      },
    }),
  );
  const toggle = await screen.findByRole("switch", { ...requireSignIn, checked: false });
  expect(current).toBe("open");
  fireEvent.click(toggle);
  await waitFor(() => expect(toggle.hasAttribute("disabled")).toBe(true));
  expect(current).toBe("open");
  saved.resolve(status(204));
  await screen.findByRole("switch", { ...requireSignIn, checked: true });
  expect(current).toBe("required");
  expect(posted).toEqual({ required: true });
});

test("does not offer to require sign-in when passkeys are unavailable", async () => {
  mount(settings(workshop(false)));
  expect((await screen.findByRole("switch", { ...requireSignIn, checked: false })).hasAttribute("disabled")).toBe(true);
});

test("a conflict leaves the switch off and enabled for another try", async () => {
  mount(settings(workshop(true, async () => status(409))));
  fireEvent.click(await screen.findByRole("switch", requireSignIn));
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("conflict");
  expect(screen.getByRole("switch", { ...requireSignIn, checked: false }).hasAttribute("disabled")).toBe(false);
});

test("a failed standalone policy read reports unavailable rather than open", async () => {
  const values: string[] = [];
  mount(
    settings(async (url, init) => (url === "/api/sign-in-policy" ? status(503) : workshop(true)(url, init)), {
      standaloneFilament: true,
      reportPolicy: (policy) => values.push(policy),
    }),
  );
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("unread");
  expect(values).toEqual(["loading", "unavailable"]);
  expect(screen.queryByRole("switch", requireSignIn)).toBeNull();
});

test("a malformed policy answer never enables the switch", async () => {
  mount(
    settings(async (url, init) =>
      url === "/api/sign-in-policy" ? Response.json({ required: "false" }) : workshop(true)(url, init),
    ),
  );
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("unread");
  expect(screen.queryByRole("switch", requireSignIn)).toBeNull();
});

test("a refused policy change leaves the confirmed value in place", async () => {
  mount(settings(workshop(true)));
  fireEvent.click(await screen.findByRole("switch", requireSignIn));
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("failed");
  expect(screen.getByRole("switch", { ...requireSignIn, checked: false }).hasAttribute("disabled")).toBe(false);
});

test("a caller who loses permission to change sign-in returns to the current Settings URL", async () => {
  const next = "/settings?category=filament#clients";
  const destination = await signInReturn(next, async () => {
    mount(settings(workshop(true, async () => status(403))));
    fireEvent.click(await screen.findByRole("switch", requireSignIn));
  });
  expect(destination).toBe(`/login?next=${encodeURIComponent(next)}`);
});
