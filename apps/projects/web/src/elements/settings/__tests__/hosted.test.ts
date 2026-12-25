import { afterEach, expect, test } from "bun:test";
import { screen, waitFor, within } from "@testing-library/dom";
import { openSetupGuide } from "../../../__tests__/setup-guide";
import type { SearchProvider } from "../../../settings/discover/api";
import {
  alertCode,
  brave,
  cleanup,
  click,
  discover,
  empty,
  place,
  row,
  searxng,
  settingsPath,
  tavily,
  testPath,
  typeValue,
} from "./fixture";

afterEach(cleanup);

test("a hosted check conflict closes its old dialog even when the replacement cannot be read", async () => {
  const view = place();
  await screen.findByRole("group", { name: "Brave Search" });
  click("Manage", row("Brave Search"));
  const dialog = within(await screen.findByRole("dialog", { name: "Manage Brave Search" }));
  view.route("POST", testPath, () => {
    view.route("GET", settingsPath, empty(503));
    return empty(409);
  });
  click("Test connection", dialog);
  await waitFor(() => expect(screen.getByRole("alert").getAttribute("data-error")).toBe("connection_changed_unread"));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(row("Brave Search").getByRole("button", { name: "Manage" })).toHaveProperty("disabled", true);
});

test.each(["", "/ingress"])("a refused provider check respects the sign-in boundary (%s)", async (ingressPath) => {
  const original = window.location.assign;
  const navigations: string[] = [];
  window.location.assign = (next) => navigations.push(String(next));
  try {
    const view = place({ ingressPath, hash: "#discover-default-provider" });
    await screen.findByRole("heading", { name: "Choose a default search provider" });
    click("Cancel");
    await screen.findByRole("group", { name: "Brave Search" });
    click("Manage", row("Brave Search"));
    const dialog = within(await screen.findByRole("dialog", { name: "Manage Brave Search" }));
    view.route("POST", testPath, empty(401));
    click("Test connection", dialog);
    expect(await alertCode()).toBe("test_failed");
    expect(navigations).toEqual(
      ingressPath ? [] : ["/login?next=%2Fsettings%3Fcategory%3Dprojects%23discover-default-provider"],
    );
  } finally {
    window.location.assign = original;
  }
});

test("a provider dialog's cancel event discards its draft and restores its opener", async () => {
  const view = place();
  await screen.findByRole("group", { name: "Tavily" });
  const opener = row("Tavily").getByRole("button", { name: "Add" });
  opener.focus();
  opener.click();
  const dialog = await screen.findByRole("dialog", { name: "Add Tavily" });
  typeValue("API key", "draft-fixture", within(dialog));
  // Verify the handler contract, not the browser's Escape-to-cancel behavior.
  const cancelled = new Event("cancel", { cancelable: true });
  dialog.dispatchEvent(cancelled);
  await view.tagged.updateComplete;
  expect(cancelled.defaultPrevented).toBe(true);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement).toBe(opener);
  opener.click();
  const reopened = within(await screen.findByRole("dialog", { name: "Add Tavily" }));
  expect(reopened.getByLabelText("API key")).toHaveProperty("value", "");
  expect(view.requests.filter(({ method }) => method === "PUT")).toEqual([]);
});

test("a session change drops a pending provider draft without announcing its late write", async () => {
  const view = place();
  const pending = Promise.withResolvers<Response>();
  view.route("PUT", settingsPath, () => pending.promise);
  await screen.findByRole("group", { name: "Tavily" });
  click("Add", row("Tavily"));
  const dialog = within(await screen.findByRole("dialog", { name: "Add Tavily" }));
  typeValue("API key", "draft-fixture", dialog);
  await view.tagged.updateComplete;
  click("Test and save", dialog);
  await dialog.findByRole("button", { name: "Checking…" });
  view.runtime.setSession(null);
  await waitFor(() => expect(Boolean(screen.queryByRole("region", { name: "Library" }))).toBe(false));
  pending.resolve(empty(204));
  view.runtime.setSession({
    epoch: 2,
    access: { role: "member", profile: "replacement", version: 1, printer_ids: null },
  });
  await screen.findByRole("group", { name: "Tavily" });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
  click("Add", row("Tavily"));
  const replacement = within(await screen.findByRole("dialog", { name: "Add Tavily" }));
  expect(replacement.getByLabelText("API key")).toHaveProperty("value", "");
});

function braveSettings(provider: SearchProvider, credentialsAvailable = true) {
  return Response.json({
    ...discover,
    providers: [searxng, provider, tavily],
    credentials_available: credentialsAvailable,
  });
}

async function manageBrave() {
  const connection = within(await screen.findByRole("group", { name: "Brave Search" }));
  const manage = connection.getByRole("button", { name: "Manage" });
  manage.focus();
  manage.click();
  return within(await screen.findByRole("dialog", { name: "Manage Brave Search" }));
}

async function editBrave() {
  click("Edit connection", await manageBrave());
  return within(await screen.findByRole("dialog", { name: "Edit Brave Search" }));
}

function expectExternalLink(link: HTMLElement, href: string) {
  expect(link.getAttribute("href")).toBe(href);
  expect(link.getAttribute("target")).toBe("_blank");
  expect(link.getAttribute("rel")).toBe("noreferrer");
}

test("keeping a saved key discards a rejected replacement; only an explicit new replacement is saved", async () => {
  const view = place();
  const edit = await editBrave();
  expect(edit.queryByLabelText("API key")).toBeNull();
  expect(edit.getByRole("button", { name: "Test and save" })).toHaveProperty("disabled", true);

  click("Replace key", edit);
  const password = await edit.findByLabelText("API key");
  expect(password).toHaveProperty("value", "");
  expect(password).toHaveProperty("type", "password");
  expect(document.activeElement).toBe(password);
  typeValue("API key", "rejected-example", edit);
  view.route("PUT", settingsPath, empty(422));
  await view.tagged.updateComplete;
  click("Test and save", edit);
  expect((await edit.findByRole("alert")).getAttribute("data-error")).toBe("key_unverified");

  click("Keep saved key", edit);
  await edit.findByRole("button", { name: "Replace key" });
  expect(edit.queryByLabelText("API key")).toBeNull();
  expect(edit.queryByRole("alert")).toBeNull();
  expect(edit.getByRole("button", { name: "Test and save" })).toHaveProperty("disabled", true);

  click("Replace key", edit);
  expect(await edit.findByLabelText("API key")).toHaveProperty("value", "");
  typeValue("API key", " replacement-example ", edit);
  view.route("PUT", settingsPath, () => {
    view.route("GET", settingsPath, braveSettings({ ...brave, connection_revision: "2" }));
    return empty(204);
  });
  await view.tagged.updateComplete;
  click("Test and save", edit);
  await waitFor(() =>
    expect(screen.getAllByRole("status").map((status) => status.getAttribute("data-state"))).toContainEqual(
      "save_provider",
    ),
  );
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(view.requests.filter(({ method }) => method !== "GET")).toEqual([
    {
      method: "PUT",
      url: settingsPath,
      body: { action: "save_provider", provider: "brave", api_key: "rejected-example" },
    },
    {
      method: "PUT",
      url: settingsPath,
      body: { action: "save_provider", provider: "brave", api_key: "replacement-example" },
    },
  ]);
});

test("canceling a replacement returns focus to Manage without writing the draft", async () => {
  const view = place();
  const edit = await editBrave();
  click("Replace key", edit);
  await edit.findByLabelText("API key");
  typeValue("API key", "discarded-example", edit);
  click("Cancel", edit);
  await view.tagged.updateComplete;
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement).toBe(row("Brave Search").getByRole("button", { name: "Manage" }));
  expect(view.requests.filter(({ method }) => method !== "GET")).toEqual([]);

  const reopened = await editBrave();
  expect(reopened.queryByLabelText("API key")).toBeNull();
  click("Replace key", reopened);
  expect(await reopened.findByLabelText("API key")).toHaveProperty("value", "");
});

test("vault unavailability blocks use of hosted keys but still allows explicit removal", async () => {
  const view = place();
  view.route("GET", settingsPath, braveSettings(brave, false));
  const manage = await manageBrave();
  expect((await manage.findByRole("alert")).getAttribute("data-error")).toBe("vault_disabled");
  expect(manage.getByRole("button", { name: "Test connection" })).toHaveProperty("disabled", true);
  expect(manage.getByRole("button", { name: "Edit connection" })).toHaveProperty("disabled", true);
  expect(row("Tavily").getByRole("button", { name: "Add" })).toHaveProperty("disabled", true);
  const guide = screen.getByRole("button", { name: "Set up Discover" });
  expect(openSetupGuide(view.tagged, guide)).toEqual(["projects.model-communities#enable-search-as-an-operator"]);

  click("Remove key", manage);
  const removal = within(await screen.findByRole("dialog", { name: "Remove Brave Search" }));
  view.route("PUT", settingsPath, () => {
    view.route("GET", settingsPath, braveSettings({ ...brave, has_api_key: false, connection_revision: "2" }, false));
    return empty(204);
  });
  click("Remove", removal);
  expect(await row("Brave Search").findByRole("button", { name: "Add" })).toHaveProperty("disabled", true);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(view.requests.find(({ method }) => method === "PUT")?.body).toEqual({
    action: "remove_provider",
    provider: "brave",
    connection_revision: "1",
  });
});

test("an unreadable key can be replaced but cannot be tested or revealed", async () => {
  const view = place();
  view.route("GET", settingsPath, braveSettings({ ...brave, has_api_key: false, key_needs_replacement: true }));
  const manage = await manageBrave();
  expect((await manage.findByRole("alert")).getAttribute("data-error")).toBe("key_needs_replacement");
  expect(manage.getByRole("button", { name: "Test connection" })).toHaveProperty("disabled", true);
  expect(manage.queryByLabelText("API key")).toBeNull();
  click("Edit connection", manage);
  const edit = within(await screen.findByRole("dialog", { name: "Edit Brave Search" }));
  click("Replace key", edit);
  expect(await edit.findByLabelText("API key")).toHaveProperty("value", "");
});

test("replacement offers HTTPS key help and terms in a separate tab without a referrer", async () => {
  const view = place();
  view.route(
    "GET",
    settingsPath,
    braveSettings({ ...brave, key_url: "https://search.example/keys", terms_url: "https://search.example/terms" }),
  );
  const edit = await editBrave();
  click("Replace key", edit);
  expectExternalLink(await edit.findByRole("link", { name: "Get an API key" }), "https://search.example/keys");
  expectExternalLink(edit.getByRole("link", { name: "Terms" }), "https://search.example/terms");
});

test("replacement does not expose non-HTTPS provider help or terms as links", async () => {
  const view = place();
  view.route(
    "GET",
    settingsPath,
    braveSettings({ ...brave, key_url: "http://search.example/keys", terms_url: "//search.example/terms" }),
  );
  const edit = await editBrave();
  click("Replace key", edit);
  await edit.findByLabelText("API key");
  expect(edit.queryByRole("link", { name: "Get an API key" })).toBeNull();
  expect(edit.queryByRole("link", { name: "Terms" })).toBeNull();
});

test("an optional provider gets its own links and never inherits the previously cancelled key", async () => {
  const view = place();
  const serper = {
    ...tavily,
    id: "serper",
    name: "Serper",
    key_url: "https://serper.example/key",
    terms_url: "https://serper.example/terms",
  };
  view.route("GET", settingsPath, Response.json({ ...discover, providers: [...discover.providers, serper] }));
  click("Add", within(await screen.findByRole("group", { name: "Tavily" })));
  const tavilyDialog = within(await screen.findByRole("dialog", { name: "Add Tavily" }));
  typeValue("API key", "abandoned-tavily-example", tavilyDialog);
  click("Cancel", tavilyDialog);
  await view.tagged.updateComplete;

  click("Add", row("Serper"));
  const dialog = within(await screen.findByRole("dialog", { name: "Add Serper" }));
  expect(dialog.getByLabelText("API key")).toHaveProperty("value", "");
  expectExternalLink(dialog.getByRole("link", { name: "Get an API key" }), "https://serper.example/key");
  expectExternalLink(dialog.getByRole("link", { name: "Terms" }), "https://serper.example/terms");
  expect(view.requests.filter(({ method }) => method !== "GET")).toEqual([]);
});

test.each([
  [200, "save_failed"],
  [429, "rate_limited"],
  [502, "save_failed"],
] as const)("replacement refused with %i leaves the key draft available for correction", async (status, code) => {
  const view = place();
  const edit = await editBrave();
  click("Replace key", edit);
  await edit.findByLabelText("API key");
  typeValue("API key", "fixture-draft-key", edit);
  view.route("PUT", settingsPath, Response.json({ error: "Refused fixture-draft-key" }, { status }));
  await view.tagged.updateComplete;
  click("Test and save", edit);
  const alert = await edit.findByRole("alert");
  expect(alert.dataset["error"]).toBe(code);
  expect(alert.textContent).not.toContain("fixture-draft-key"); // allow-text-assert: the key is absent from the alert
  expect(edit.getByLabelText("API key")).toHaveProperty("value", "fixture-draft-key");
  click("Cancel", edit);
  const manage = await manageBrave();
  expect(manage.getByRole("time").getAttribute("datetime")).toBe("2023-11-14T22:13:20.000Z");
});

test("a successful test confirms the refreshed connection without asking for or sending a key", async () => {
  const view = place();
  view.route("GET", settingsPath, braveSettings({ ...brave, connection_error: "Provider unavailable" }));
  const manage = await manageBrave();
  expect(manage.getByRole("status").querySelector("[data-state]")?.getAttribute("data-state")).toBe("disconnected");
  expect(manage.getByRole("alert").getAttribute("data-error")).toBe("connection_failed");
  const pending = Promise.withResolvers<Response>();
  view.route("POST", testPath, () => pending.promise);
  click("Test connection", manage);
  await waitFor(() => expect(manage.getByRole("button", { name: "Test connection" })).toHaveProperty("disabled", true));
  expect(manage.queryByLabelText("API key")).toBeNull();
  expect(manage.queryByRole("alert")).toBeNull();
  view.route("GET", settingsPath, braveSettings(brave));
  pending.resolve(empty(204));
  await waitFor(() =>
    expect(manage.getAllByRole("status").map((status) => status.getAttribute("data-state"))).toContainEqual("verified"),
  );
  expect(manage.queryByRole("alert")).toBeNull();
  expect(view.requests.filter(({ method }) => method !== "GET")).toEqual([
    { method: "POST", url: testPath, body: { provider: "brave" } },
  ]);
});

test.each([
  {
    failure: "rate limit",
    code: "rate_limited",
    reply: () => empty(429),
  },
  {
    failure: "malformed successful response",
    code: "test_failed",
    reply: () => Response.json({ error: "private upstream detail" }),
  },
  {
    failure: "server error",
    code: "test_failed",
    reply: () => Response.json({ error: "private upstream detail" }, { status: 500 }),
  },
  {
    failure: "transport error",
    code: "test_failed",
    reply: () => Promise.reject(new TypeError("Connection lost")),
  },
])("a $failure leaves the saved key testable without certifying it", async ({ code, reply }) => {
  const view = place();
  const manage = await manageBrave();
  view.route("POST", testPath, reply);
  click("Test connection", manage);
  const alert = await manage.findByRole("alert");
  expect(alert.getAttribute("data-error")).toBe(code);
  expect(alert.textContent).not.toContain("private upstream detail"); // allow-text-assert: the upstream body stays private
  expect(manage.getByRole("time").getAttribute("datetime")).toBe("2023-11-14T22:13:20.000Z");
  expect(manage.getByRole("button", { name: "Test connection" })).toHaveProperty("disabled", false);
  expect(manage.getAllByRole("status").map((status) => status.getAttribute("data-state"))).not.toContainEqual(
    "verified",
  );
  view.route("POST", testPath, empty(204));
  click("Test connection", manage);
  await waitFor(() =>
    expect(manage.getAllByRole("status").map((status) => status.dataset["state"])).toContainEqual("verified"),
  );
  expect(manage.queryByRole("alert")).toBeNull();
});

test("a check conflict with an unread connection focuses the provider row instead of disabled Manage", async () => {
  const view = place();
  const manage = await manageBrave();
  view.route("POST", testPath, () => {
    view.route("GET", settingsPath, empty(503));
    return empty(409);
  });
  click("Test connection", manage);
  await waitFor(() => expect(screen.getByRole("alert").getAttribute("data-error")).toBe("connection_changed_unread"));
  expect(screen.queryByRole("dialog")).toBeNull();
  const provider = screen.getByRole("group", { name: "Brave Search" });
  expect(within(provider).getByRole("button", { name: "Manage" })).toHaveProperty("disabled", true);
  expect(provider.contains(document.activeElement)).toBe(true);
  expect(document.activeElement).toHaveProperty("tabIndex", -1);
});
