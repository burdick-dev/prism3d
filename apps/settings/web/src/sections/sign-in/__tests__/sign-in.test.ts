import { afterEach, expect, test } from "bun:test";
import type { FetchApi } from "@prism3d/shared/runtime";
import { fireEvent, waitFor, within } from "@testing-library/dom";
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

function workshop(passkeys: boolean, save: FetchApi = async () => status(500), required = false): FetchApi {
  return async (url, init) => {
    if (url === "/api/sign-in-policy") return init.method === "POST" ? save(url, init) : Response.json({ required });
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

test.each([false, true])(
  "without passkeys the disabled policy offers local HTTPS guidance (standalone: %s)",
  async (standaloneFilament) => {
    const section = mount(settings(workshop(false), { standaloneFilament }));
    const toggle = await screen.findByRole("switch", { ...requireSignIn, checked: false });
    expect(toggle.hasAttribute("disabled")).toBe(true);
    const entries: unknown[] = [];
    section.addEventListener("learn-more", (event) => {
      if (event instanceof CustomEvent) entries.push(event.detail);
    });
    fireEvent.click(screen.getByRole("button", { name: "Set up HTTPS" }));
    expect(entries).toEqual(["help.https-address"]);
    expect(toggle.getAttribute("aria-checked")).toBe("false");
  },
);

test("a deployment without passkeys can still turn off a saved sign-in requirement", async () => {
  let posted: unknown;
  mount(
    settings(
      workshop(
        false,
        async (_url, init) => {
          if (typeof init.body === "string") posted = JSON.parse(init.body);
          return status(204);
        },
        true,
      ),
    ),
  );
  fireEvent.click(await screen.findByRole("switch", { ...requireSignIn, checked: true }));
  await screen.findByRole("switch", { ...requireSignIn, checked: false });
  expect(posted).toEqual({ required: false });
});

test("deployment-configured OIDC and OAuth providers are shown without local editing controls", async () => {
  mount(
    settings(async (url, init) =>
      url === "/api/identity-providers"
        ? Response.json([
            { id: "one", name: "Example Workshop", protocol: "oidc" },
            { id: "two", name: "Example Forge", protocol: "oauth2" },
          ])
        : workshop(true)(url, init),
    ),
  );
  await screen.findByRole("switch", requireSignIn);
  for (const name of ["Example Workshop", "Example Forge"]) {
    const provider = within(screen.getByRole("article", { name }));
    expect(provider.getByText(name)).toBeInstanceOf(HTMLElement);
    expect(provider.queryAllByRole("button")).toHaveLength(0);
  }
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

test("a dropped policy write leaves the confirmed value in place and the switch can retry", async () => {
  let online = false;
  mount(
    settings(
      workshop(true, async () => {
        if (!online) throw new TypeError("Disconnected");
        return status(204);
      }),
    ),
  );
  const toggle = await screen.findByRole("switch", { ...requireSignIn, checked: false });
  fireEvent.click(toggle);
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("failed");
  expect(toggle.getAttribute("aria-checked")).toBe("false");
  online = true;
  fireEvent.click(toggle);
  await screen.findByRole("switch", { ...requireSignIn, checked: true });
  expect(screen.queryByRole("alert")).toBeNull();
});

test("an expired policy read cannot offer edits and returns to the complete Settings bookmark", async () => {
  const next = "/settings?category=filament#clients";
  const destination = await signInReturn(next, async () => {
    mount(settings(async (url, init) => (url === "/api/sign-in-policy" ? status(401) : workshop(true)(url, init))));
  });
  expect(destination).toBe(`/login?next=${encodeURIComponent(next)}`);
  expect(screen.queryByRole("switch", requireSignIn)).toBeNull();
});

test("a caller who loses permission to change sign-in returns to the current Settings URL", async () => {
  const next = "/settings?category=filament#clients";
  const destination = await signInReturn(next, async () => {
    mount(settings(workshop(true, async () => status(403))));
    fireEvent.click(await screen.findByRole("switch", requireSignIn));
  });
  expect(destination).toBe(`/login?next=${encodeURIComponent(next)}`);
});
