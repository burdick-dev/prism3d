import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import {
  alertCode,
  brave,
  cleanup,
  click,
  discover,
  empty,
  place,
  row,
  settingsPath,
  tavily,
  testPath,
  typeValue,
} from "./fixture";

afterEach(cleanup);

test("Member card help opens the Library articles without changing the search provider", async () => {
  const { tagged, requests } = place();
  const entries: unknown[] = [];
  tagged.addEventListener("learn-more", (event) => {
    if (event instanceof CustomEvent) entries.push(event.detail);
  });
  async function openHelp(name: string) {
    const card = within(await screen.findByRole("region", { name }));
    click("Learn more", card);
  }
  await openHelp("Search providers");
  await openHelp("Discover communities");
  await openHelp("Connected accounts");
  await openHelp("Project configuration");
  click("Manage", row("SearXNG"));
  await openHelp("Built-in search (SearXNG)");
  expect(entries).toEqual([
    "projects.search-providers",
    "projects.discover-communities",
    "projects.connected-accounts",
    "projects.project-configuration",
    "projects.built-in-search",
  ]);
  expect(requests.filter(({ method }) => method !== "GET")).toEqual([]);
  expect(screen.queryByRole("region", { name: "Storage locations" })).toBeNull();
});

test("an installed built-in search bookmark opens its overview rather than an editable selection", async () => {
  place({ hash: "#built-in-search" });
  const overview = await screen.findByRole("region", { name: "Built-in search (SearXNG)" });
  expect(overview.id).toBe("built-in-search");
  expect(screen.queryByRole("checkbox")).toBeNull();
});

test("Library can retry a failed owner request; the connected-accounts shortcut is still available", async () => {
  const view = place({
    ingressPath: "/ingress",
    session: { epoch: 1, access: { role: "admin", profile: "admin", version: 1 } },
  });
  view.route("GET", settingsPath, empty(503));
  view.route(
    "GET",
    "/api/projects/storage/settings",
    Response.json({ revision: "1", can_add_s3: false, roots: [], locations: [] }),
  );
  expect(await alertCode()).toBe("discover_unavailable");
  expect(view.availability).toEqual([true]);
  const account = screen.getByRole<HTMLAnchorElement>("link", { name: "Manage connected accounts" });
  expect(account.getAttribute("href")).toBe("/ingress/settings?category=general#connected-accounts");
  account.click();
  expect(view.navigated).toEqual(["/ingress/settings?category=general#connected-accounts"]);
  view.route("GET", settingsPath, Response.json(discover));
  click("Retry Discover settings");
  await screen.findByRole("heading", { name: "Search providers" });
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.getByRole("heading", { name: "Storage locations" })).toBeTruthy();
});

test("Library reports unavailable main connection sections without suppressing their retry UI", async () => {
  const view = place({ session: { epoch: 1, access: { role: "admin", profile: "admin", version: 1 } } });
  view.route("GET", settingsPath, empty(503));
  view.route("GET", "/api/projects/storage/settings", empty(503));
  await screen.findByRole("button", { name: "Retry Discover settings" });
  await screen.findByRole("button", { name: "Retry storage settings" });
  expect(view.availability.at(-1)).toBe(false);
  expect(screen.getByRole("link", { name: "Manage connected accounts" })).toBeTruthy();
});

test.each([401, 403, 404, 502, 503])(
  "a Discover read with %i reports unavailability without requesting sign-in",
  async (status) => {
    const original = window.location.assign;
    const navigations: string[] = [];
    window.location.assign = (href) => navigations.push(String(href));
    try {
      const view = place();
      view.route("GET", settingsPath, empty(status));
      expect(await alertCode()).toBe("discover_unavailable");
      expect(view.availability.at(-1)).toBe(false);
      expect(navigations).toEqual([]);
      expect(view.navigated).toEqual([]);
      expect(screen.getByRole("button", { name: "Retry Discover settings" })).toHaveProperty("disabled", false);
    } finally {
      window.location.assign = original;
    }
  },
);

test("no Library section or requests are made for an uninstalled Projects app", async () => {
  const view = place({ installed: false });
  await view.tagged.updateComplete;
  expect(view.availability).toEqual([false]);
  expect(view.requests).toEqual([]);
  expect(screen.queryByRole("region", { name: "Library" })).toBeNull();
});

test("Library keeps an admin's revision disclosure closed until the initial storage read settles", async () => {
  const view = place({ session: { epoch: 1, access: { role: "admin", profile: "admin", version: 1 } } });
  const storagePath = "/api/projects/storage/settings";
  const policyPath = "/api/projects/revision-policies";
  const pending = Promise.withResolvers<Response>();
  view.route("GET", storagePath, () => pending.promise);
  await screen.findByRole("heading", { name: "Project configuration" });
  expect(screen.queryByRole("button", { name: "Revision policies" })).toBeNull();
  expect(view.requests.some(({ url }) => url === policyPath)).toBe(false);
  pending.resolve(Response.json({ revision: "1", can_add_s3: false, roots: [], locations: [] }));
  const button = await screen.findByRole("button", { name: "Revision policies" });
  expect(button.getAttribute("aria-expanded")).toBe("false");
  button.click();
  const form = within(await screen.findByRole("form", { name: "Revision policies" }));
  expect(form.getByRole("combobox", { name: "Policy scope" })).toHaveProperty("value", "");
  await form.findByRole("alert");
  expect(view.requests.some(({ url }) => url === policyPath)).toBe(true);
});

test("a member can add a community, but an invalid domain never submits", async () => {
  const view = place();
  await screen.findByRole("heading", { name: "Discover communities" });
  typeValue("Name", "Bench Models");
  typeValue("Domain", "https://bench.example/models");
  await view.tagged.updateComplete;
  click("Add community");
  expect(await alertCode()).toBe("invalid_domain");
  expect(view.requests.filter(({ method }) => method === "PUT")).toEqual([]);
  typeValue("Domain", "BENCH.example");
  view.route("PUT", settingsPath, () => {
    const community = { name: "Bench Models", domain: "bench.example", custom: true };
    view.route("GET", settingsPath, Response.json({ ...discover, communities: [...discover.communities, community] }));
    return empty(204);
  });
  await view.tagged.updateComplete;
  click("Add community");
  await screen.findByRole("button", { name: "Remove Bench Models" });
  await waitFor(() => expect(screen.getByLabelText("Domain")).toHaveProperty("value", ""));
  expect(screen.getByRole("button", { name: "Remove Model Club" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Remove Printables" })).toBeNull();
  expect(view.requests.find(({ method }) => method === "PUT")?.body).toEqual({
    action: "add_community",
    community: { name: "Bench Models", domain: "bench.example" },
  });
});

test("adding a hosted key preserves the failed draft and never echoes a credential in the error", async () => {
  const view = place();
  const storageLengths = [localStorage.length, sessionStorage.length];
  await screen.findByRole("group", { name: "Tavily" });
  expect(screen.queryByLabelText("API key")).toBeNull();
  expect(screen.queryByRole("combobox", { name: "Provider" })).toBeNull();
  click("Add", row("Tavily"));
  const dialog = within(await screen.findByRole("dialog", { name: "Add Tavily" }));
  expect(dialog.getByLabelText("API key")).toHaveProperty("type", "password");
  typeValue("API key", "   ", dialog);
  await view.tagged.updateComplete;
  expect(dialog.getByRole("button", { name: "Test and save" })).toHaveProperty("disabled", true);
  typeValue("API key", " example-key ", dialog);
  await view.tagged.updateComplete;
  view.route("PUT", settingsPath, Response.json({ error: "example-key is private" }, { status: 422 }));
  click("Test and save", dialog);
  expect(await alertCode()).toBe("key_unverified");
  expect(screen.getByRole("alert").textContent).not.toContain("example-key"); // allow-text-assert: the private key is absent
  expect(dialog.getByLabelText("API key")).toHaveProperty("value", " example-key ");
  view.route("PUT", settingsPath, () => {
    view.route(
      "GET",
      settingsPath,
      Response.json({
        ...discover,
        providers: [brave, { ...tavily, has_api_key: true, connection_revision: "2" }],
      }),
    );
    return empty(204);
  });
  click("Test and save", dialog);
  await waitFor(() => expect(row("Tavily").getByRole("button", { name: "Manage" })).toHaveProperty("disabled", false));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByLabelText("API key")).toBeNull();
  expect(row("Brave Search").getByRole("button", { name: "Manage" })).toHaveProperty("disabled", false);
  expect([localStorage.length, sessionStorage.length]).toEqual(storageLengths);
  expect(view.requests.filter(({ method }) => method === "PUT").at(-1)?.body).toEqual({
    action: "save_provider",
    provider: "tavily",
    api_key: "example-key",
  });
  expect(view.requests.some(({ url }) => url === testPath)).toBe(false);
});

test("a hosted removal conflict closes the stale confirmation and reloads its revision", async () => {
  const view = place();
  await screen.findByRole("group", { name: "Brave Search" });
  const revised = { ...brave, connection_revision: "42" };
  view.route("PUT", settingsPath, () => {
    view.route("GET", settingsPath, Response.json({ ...discover, providers: [revised, tavily] }));
    return empty(409);
  });
  await confirmRemoval();
  expect(await alertCode()).toBe("connection_changed");
  expect(screen.queryByRole("dialog")).toBeNull();
  view.route("PUT", settingsPath, () => {
    view.route("GET", settingsPath, Response.json({ ...discover, providers: [{ ...revised, has_api_key: false }] }));
    return empty(204);
  });
  await confirmRemoval();
  await row("Brave Search").findByRole("button", { name: "Add" });
  expect(view.requests.filter(({ method }) => method === "PUT").map(({ body }) => body)).toEqual([
    { action: "remove_provider", provider: "brave", connection_revision: "1" },
    { action: "remove_provider", provider: "brave", connection_revision: "42" },
  ]);
});

async function confirmRemoval() {
  click("Manage", row("Brave Search"));
  const manage = within(await screen.findByRole("dialog", { name: "Manage Brave Search" }));
  click("Remove key", manage);
  const confirm = within(await screen.findByRole("dialog", { name: "Remove Brave Search" }));
  click("Remove", confirm);
}

test("checking a saved provider never asks for a secret or certifies an unread status", async () => {
  const view = place();
  await screen.findByRole("group", { name: "Brave Search" });
  click("Manage", row("Brave Search"));
  const dialog = within(await screen.findByRole("dialog", { name: "Manage Brave Search" }));
  expect(dialog.queryByLabelText("API key")).toBeNull();
  view.route("POST", testPath, () => {
    view.route("GET", settingsPath, empty(503));
    return empty(204);
  });
  click("Test connection", dialog);
  await waitFor(() => expect(screen.getByRole("alert").getAttribute("data-error")).toBe("check_unread"));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(row("Brave Search").getByRole("button", { name: "Manage" })).toHaveProperty("disabled", true);
  expect(view.requests.find(({ method }) => method === "POST")?.body).toEqual({ provider: "brave" });
  view.route("GET", settingsPath, Response.json(discover));
  click("Retry Discover settings");
  await waitFor(() =>
    expect(row("Brave Search").getByRole("button", { name: "Manage" })).toHaveProperty("disabled", false),
  );
});

test("an invalid Discover settings answer offers a retry without declaring the installed section absent", async () => {
  const view = place();
  view.route("GET", settingsPath, Response.json({ providers: [], credentials_available: true }));
  expect(await alertCode()).toBe("discover_unavailable");
  expect(view.availability).toEqual([true]);
  expect(screen.queryByRole("heading", { name: "Search providers" })).toBeNull();
  view.route("GET", settingsPath, Response.json({ ...discover, providers: [] }));
  click("Retry Discover settings");
  const providers = within(await screen.findByRole("region", { name: "Search providers" }));
  expect(providers.queryByRole("group", { name: "Brave Search" })).toBeNull();
  expect(screen.getByRole("button", { name: "Remove Model Club" })).toHaveProperty("disabled", false);
});

test.each([
  [409, "community_conflict"],
  [422, "community_invalid"],
  [429, "rate_limited"],
] as const)(
  "a refused community draft (%i) stays editable and does not alter the saved filters",
  async (status, code) => {
    const view = place();
    view.route("PUT", settingsPath, empty(status));
    await screen.findByRole("heading", { name: "Discover communities" });
    typeValue("Name", "Bench Models");
    typeValue("Domain", "bench.example");
    await view.tagged.updateComplete;
    click("Add community");
    expect(await alertCode()).toBe(code);
    expect(screen.getByRole("textbox", { name: "Domain" })).toHaveProperty("value", "bench.example");
    expect(screen.getByRole("button", { name: "Remove Model Club" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Remove Bench Models" })).toBeNull();
  },
);

test.each([422, 502])("a refused removal (%i) leaves the saved community and can be retried", async (status) => {
  const view = place();
  view.route("PUT", settingsPath, empty(status));
  const remove = await screen.findByRole("button", { name: "Remove Model Club" });
  remove.click();
  expect(await alertCode()).toBe("save_failed");
  expect(remove).toHaveProperty("disabled", false);
  view.route("PUT", settingsPath, () => {
    view.route("GET", settingsPath, Response.json({ ...discover, communities: [] }));
    return empty(204);
  });
  remove.click();
  await waitFor(() => {
    expect(Boolean(screen.queryByRole("button", { name: "Remove Model Club" }))).toBe(false);
    expect(row("Brave Search").getByRole("button", { name: "Manage" })).toHaveProperty("disabled", false);
  });
});

test("after saving a removal, a failed reload cannot present stale filters as current", async () => {
  const view = place();
  view.route("PUT", settingsPath, () => {
    view.route("GET", settingsPath, empty(503));
    return empty(204);
  });
  (await screen.findByRole("button", { name: "Remove Model Club" })).click();
  await waitFor(() => expect(screen.getByRole("alert").getAttribute("data-error")).toBe("reload_failed"));
  expect(screen.getByRole("button", { name: "Remove Model Club" })).toHaveProperty("disabled", true);
  view.route("GET", settingsPath, Response.json({ ...discover, communities: [] }));
  click("Retry Discover settings");
  await waitFor(() => expect(Boolean(screen.queryByRole("button", { name: "Remove Model Club" }))).toBe(false));
  expect(screen.queryByRole("alert")).toBeNull();
});

test("modified shortcut activation leaves native navigation alone", async () => {
  const view = place();
  const shortcut = await screen.findByRole("link", { name: "Manage connected accounts" });
  const activation = new MouseEvent("click", { bubbles: true, cancelable: true, ctrlKey: true });
  fireEvent(shortcut, activation);
  expect(activation.defaultPrevented).toBe(false);
  expect(view.navigated).toEqual([]);
});
