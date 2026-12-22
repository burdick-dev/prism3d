import { expect, test } from "bun:test";
import { render, screen, waitFor, waitForElementToBeRemoved, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import {
  brave,
  enginesPath,
  searxng,
  settings,
  settingsPath,
  tavily,
  testPath,
} from "../../projects/__tests__/fixtures";
import { Settings } from "../settings";

async function openSettings() {
  window.history.replaceState(null, "", "/settings?category=projects");
  const user = userEvent.setup();
  render(<Settings />);
  const projects = within(await screen.findByRole("region", { name: "Library" }));
  const row = (name: string) => within(projects.getByRole("group", { name }));
  async function open(name: string, action = "Manage") {
    await user.click(row(name).getByRole("button", { name: action }));
    return within(await projects.findByRole("dialog", { name: `${action} ${name}` }));
  }
  return { user, projects, row, open };
}

const checked = 1_735_732_800;
const savedBrave = { ...brave, connection_revision: "first", checked_at: checked };
const savedTavily = { ...tavily, connection_revision: "second", has_api_key: true, checked_at: checked };
const failedTavily = { ...savedTavily, connection_error: "Tavily refused the saved key.", checked_at: checked + 60 };
const both = {
  ...settings,
  providers: [searxng, savedBrave, savedTavily],
};
const tavilyFailure = { ...both, providers: [searxng, savedBrave, failedTavily] };
const installedEngines = { [`GET ${enginesPath}`]: { body: { available: ["example"], selected: ["example"] } } };

test("Library lists independent connections, not a key form or provider selector", async () => {
  const api = fakeApi({ ...installedEngines, [`GET ${settingsPath}`]: { body: both } });
  const { projects, row } = await openSettings();
  expect(await projects.findByRole("heading", { name: "Search providers" })).toBeTruthy();
  expect(await row("SearXNG").findByText(/built in.*no key.*engines: example/i)).toBeTruthy();
  expect(row("Brave Search").getByText("Connected")).toBeTruthy();
  expect(row("Tavily").getByRole("time").getAttribute("datetime")).toBe("2025-01-01T12:00:00.000Z");
  expect(projects.queryByLabelText("API key")).toBeNull();
  expect(projects.queryByRole("combobox", { name: "Provider" })).toBeNull();
  expect(projects.queryByText("Serper")).toBeNull();
  expect(projects.getByRole("heading", { name: "Discover communities" })).toBeTruthy();
  expect(api.sent("POST", testPath)).toEqual([]);
});

test("adding Tavily tests and saves once without changing Brave or retaining a draft", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`PUT ${settingsPath}`]: () => {
      api.route(`GET ${settingsPath}`, { body: both });
      return { status: 204 };
    },
  });
  const { projects, user, row, open } = await openSettings();
  const form = await open("Tavily", "Add");
  const key = form.getByLabelText("API key");
  expect(key).toHaveProperty("type", "password");
  const save = form.getByRole("button", { name: "Test and save" });
  await user.type(key, "  ");
  expect(save).toHaveProperty("disabled", true);
  await user.type(key, "example  ");
  await user.click(save);
  expect(await row("Tavily").findByRole("button", { name: "Manage" })).toBeTruthy();
  expect(projects.getByText("Search provider connected.")).toBeTruthy();
  expect(row("Brave Search").getByRole("button", { name: "Manage" })).toBeTruthy();
  expect(projects.queryByLabelText("API key")).toBeNull();
  expect(api.sent("POST", testPath)).toEqual([]);
  expect(nth(api.sent("PUT", settingsPath), 0).body).toEqual({
    action: "save_provider",
    provider: "tavily",
    api_key: "example",
  });
  expect(localStorage.length).toBe(0);
  expect(sessionStorage.length).toBe(0);
});

test("a migrated connection is saved but not verified until its first successful test", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: { ...both, providers: [{ ...savedBrave, checked_at: null }] } },
    [`POST ${testPath}`]: { status: 204 },
  });
  const { open, user } = await openSettings();
  const dialog = await open("Brave Search");
  expect(dialog.getByText(/not checked yet/i)).toBeTruthy();
  expect(dialog.queryByRole("time")).toBeNull();
  api.route(`GET ${settingsPath}`, { body: { ...both, providers: [savedBrave] } });
  await user.click(dialog.getByRole("button", { name: "Test connection" }));
  expect(await dialog.findByText("Connected")).toBeTruthy();
  expect(dialog.getByRole("time").getAttribute("datetime")).toBe("2025-01-01T12:00:00.000Z");
});

test("a refresh drops only the failure of a replaced key, even when both checks have the same second", async () => {
  const failedBrave = { ...savedBrave, connection_error: "Brave refused the saved key." };
  const api = fakeApi({
    [`GET ${settingsPath}`]: {
      body: { ...both, providers: [searxng, failedBrave, { ...failedTavily, checked_at: checked }] },
    },
    [`PUT ${settingsPath}`]: { status: 204 },
  });
  const { user, projects, row, open } = await openSettings();
  for (const name of ["Brave Search", "Tavily"]) {
    const dialog = await open(name);
    expect(dialog.getByText("Not connected")).toBeTruthy();
    expect(dialog.getByRole("alert").getAttribute("data-error")).toBe("connection_failed");
    await user.click(dialog.getByRole("button", { name: "Close" }));
  }
  const replacement = { ...savedTavily, connection_revision: "third" };
  api.route(`GET ${settingsPath}`, {
    body: { ...both, providers: [searxng, failedBrave, replacement], communities: [] },
  });
  await user.click(projects.getByRole("button", { name: "Remove Model Club" }));
  await projects.findByText("Community removed.");
  expect(row("Brave Search").getByText("Not connected")).toBeTruthy();
  expect(row("Tavily").getByText("Connected")).toBeTruthy();
  expect(row("Tavily").getByRole("time").getAttribute("datetime")).toBe("2025-01-01T12:00:00.000Z");
  expect((await open("Tavily")).queryByRole("alert")).toBeNull();
});

test("a key removed during a test closes the stale dialog and refreshes Settings", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: both },
    [`POST ${testPath}`]: { status: 409 },
  });
  const { user, projects, row, open } = await openSettings();
  const dialog = await open("Tavily");
  api.route(`GET ${settingsPath}`, { body: settings });
  await user.click(dialog.getByRole("button", { name: "Test connection" }));
  expect(await row("Tavily").findByText("Not added")).toBeTruthy();
  expect(row("Tavily").queryByRole("time")).toBeNull();
  expect(projects.queryByRole("dialog")).toBeNull();
  expect(projects.getByRole("alert").getAttribute("data-error")).toBe("connection_changed");
  expect(row("Brave Search").getByText("Connected")).toBeTruthy();
});

test("a successful test cannot certify a connection when its settings cannot be reloaded", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: both },
    [`POST ${testPath}`]: { status: 204 },
  });
  const { user, projects, row, open } = await openSettings();
  const dialog = await open("Tavily");
  api.route(`GET ${settingsPath}`, { status: 503 });
  await user.click(dialog.getByRole("button", { name: "Test connection" }));
  const retry = await projects.findByRole("button", { name: "Retry Discover settings" });
  expect(projects.queryByText("Connected")).toBeNull();
  api.route(`GET ${settingsPath}`, { body: settings });
  await user.click(retry);
  await projects.findByRole("heading", { name: "Search providers" });
  expect(row("Tavily").getByText("Not added")).toBeTruthy();
});

test("a replacement during a retry inherits neither the earlier failure nor the superseded test", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: both },
    [`POST ${testPath}`]: { status: 502 },
  });
  const { user, projects, row, open } = await openSettings();
  const dialog = await open("Tavily");
  const button = dialog.getByRole("button", { name: "Test connection" });
  api.route(`GET ${settingsPath}`, { body: tavilyFailure });
  await user.click(button);
  expect(await dialog.findByText("Not connected")).toBeTruthy();
  api.route(`POST ${testPath}`, { status: 409 });
  api.route(`GET ${settingsPath}`, {
    body: { ...both, providers: [{ ...savedTavily, connection_revision: "replacement", checked_at: null }] },
  });
  await user.click(button);
  expect(await row("Tavily").findByText(/not checked yet/i)).toBeTruthy();
  expect(row("Tavily").queryByRole("time")).toBeNull();
  expect(projects.queryByRole("dialog")).toBeNull();
  expect((await open("Tavily")).queryByRole("alert")).toBeNull();
});

test("testing a saved key never asks for it; only the tested connection changes status", async () => {
  let finish = () => {};
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: both },
    [`POST ${testPath}`]: () =>
      new Promise((resolve) => {
        finish = () => resolve({ status: 502, body: { error: "private message" } });
      }),
  });
  const { user, row, open } = await openSettings();
  const dialog = await open("Tavily");
  expect(dialog.queryByLabelText("API key")).toBeNull();
  const testConnection = dialog.getByRole("button", { name: "Test connection" });
  api.route(`GET ${settingsPath}`, { body: tavilyFailure });
  await user.click(testConnection);
  try {
    expect(dialog.getByText(/Checking/)).toBeTruthy();
    expect(testConnection).toHaveProperty("disabled", true);
    expect(dialog.getByRole("button", { name: "Edit connection" })).toHaveProperty("disabled", true);
  } finally {
    finish();
  }
  expect(await dialog.findByText("Not connected")).toBeTruthy();
  expect(dialog.getByRole("alert").getAttribute("data-error")).toBe("connection_failed");
  expect(dialog.getByRole("alert").textContent).toBe("Tavily refused the saved key.");
  expect(dialog.getByRole("time").getAttribute("datetime")).toBe("2025-01-01T12:01:00.000Z");
  expect(nth(api.sent("POST", testPath), 0).body).toEqual({ provider: "tavily" });
  await user.click(dialog.getByRole("button", { name: "Close" }));
  expect(row("Tavily").getByText("Not connected")).toBeTruthy();
  expect(row("Brave Search").getByText("Connected")).toBeTruthy();
  api.route(`POST ${testPath}`, { status: 204 });
  api.route(`GET ${settingsPath}`, {
    body: { ...both, providers: [savedBrave, { ...savedTavily, checked_at: checked + 60 }] },
  });
  const retry = await open("Tavily");
  await user.click(retry.getByRole("button", { name: "Test connection" }));
  expect(await retry.findByText("Connected")).toBeTruthy();
  expect(retry.queryByRole("alert")).toBeNull();
  expect(api.sent("PUT", settingsPath)).toEqual([]);
});

test.each([
  [429, "rate_limited"],
  [200, "test_failed"],
  [500, "test_failed"],
] as const)("an inconclusive test (%i) does not overwrite the saved health or timestamp", async (status, code) => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: both },
    [`POST ${testPath}`]: { status, body: { error: "private message" } },
  });
  const { user, open } = await openSettings();
  const dialog = await open("Tavily");
  const button = dialog.getByRole("button", { name: "Test connection" });
  await user.click(button);
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe(code);
  expect(dialog.getByText("Connected")).toBeTruthy();
  expect(dialog.getByRole("time").getAttribute("datetime")).toBe("2025-01-01T12:00:00.000Z");
  expect(dialog.queryByLabelText("API key")).toBeNull();
  api.route(`POST ${testPath}`, { status: 204 });
  await user.click(button);
  expect(await dialog.findByText("Connection test passed.")).toBeTruthy();
  expect(dialog.queryByRole("alert")).toBeNull();
});

test("a passed test cannot overwrite a more recent saved search failure", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: both },
    [`POST ${testPath}`]: { status: 204 },
  });
  const { user, open } = await openSettings();
  const dialog = await open("Tavily");
  api.route(`GET ${settingsPath}`, { body: tavilyFailure });
  await user.click(dialog.getByRole("button", { name: "Test connection" }));
  expect(await dialog.findByText("Connection test passed.")).toBeTruthy();
  expect(dialog.getByText("Not connected")).toBeTruthy();
  expect(dialog.getByRole("alert").textContent).toBe("Tavily refused the saved key.");
  expect(dialog.getByRole("time").getAttribute("datetime")).toBe("2025-01-01T12:01:00.000Z");
});

test("an unreadable key can be replaced but not reused", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: { ...settings, providers: [{ ...brave, key_needs_replacement: true }] } },
    [`PUT ${settingsPath}`]: () => {
      api.route(`GET ${settingsPath}`, { body: both });
      return { status: 204 };
    },
  });
  const { user, open, row } = await openSettings();
  const dialog = await open("Brave Search");
  expect(dialog.getByRole("alert").getAttribute("data-error")).toBe("key_needs_replacement");
  expect(dialog.getByRole("button", { name: "Test connection" })).toHaveProperty("disabled", true);
  await user.click(dialog.getByRole("button", { name: "Edit connection" }));
  await user.click(dialog.getByRole("button", { name: "Replace key" }));
  await user.type(dialog.getByLabelText("API key"), "new-example");
  await user.click(dialog.getByRole("button", { name: "Test and save" }));
  expect(await row("Brave Search").findByText("Connected")).toBeTruthy();
  expect(nth(api.sent("PUT", settingsPath), 0).body).toEqual({
    action: "save_provider",
    provider: "brave",
    api_key: "new-example",
  });
});

test("personal community changes leave the saved provider and key alone", async () => {
  const bench = { domain: "bench.example", name: "Bench Models", custom: true };
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`PUT ${settingsPath}`]: () => {
      api.route(`GET ${settingsPath}`, {
        body: { ...settings, communities: [...settings.communities, bench] },
      });
      return { status: 204 };
    },
  });
  const { user, projects } = await openSettings();
  await user.type(await projects.findByLabelText("Name"), "Bench Models");
  await user.type(projects.getByLabelText("Domain"), "HTTPS://bench.example/recent");
  await user.click(projects.getByRole("button", { name: "Add community" }));
  expect(await projects.findByRole("alert")).toBeTruthy();
  expect(api.sent("PUT", settingsPath)).toHaveLength(0);

  await user.clear(projects.getByLabelText("Domain"));
  await user.type(projects.getByLabelText("Domain"), "BENCH.example");
  await user.click(projects.getByRole("button", { name: "Add community" }));
  expect(await projects.findByRole("button", { name: "Remove Bench Models" })).toBeTruthy();
  expect(projects.queryByRole("button", { name: "Remove Printables" })).toBeNull();
  expect(nth(api.sent("PUT", settingsPath), 0).body).toEqual({
    action: "add_community",
    community: { domain: "bench.example", name: "Bench Models" },
  });
  api.route(`PUT ${settingsPath}`, () => {
    api.route(`GET ${settingsPath}`, { body: { ...settings, communities: [settings.communities[0], bench] } });
    return { status: 204 };
  });
  await user.click(projects.getByRole("button", { name: "Remove Model Club" }));
  await waitFor(() => expect(projects.queryByRole("button", { name: "Remove Model Club" })).toBeNull());
  expect(nth(api.sent("PUT", settingsPath), 1).body).toEqual({
    action: "remove_community",
    domain: "models.example",
  });
  expect(
    within(projects.getByRole("group", { name: "Brave Search" })).getByRole("button", { name: "Manage" }),
  ).toBeTruthy();
});

test.each([
  [409, "community_conflict"],
  [422, "community_invalid"],
] as const)("a rejected community add (%i) preserves the draft for correction", async (status, code) => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`PUT ${settingsPath}`]: { status },
  });
  const { user, projects } = await openSettings();
  await user.type(await projects.findByLabelText("Name"), "Bench Models");
  await user.type(projects.getByLabelText("Domain"), "bench.example");
  await user.click(projects.getByRole("button", { name: "Add community" }));
  expect((await projects.findByRole("alert")).getAttribute("data-error")).toBe(code);
  expect(projects.getByLabelText("Domain")).toHaveProperty("value", "bench.example");
  expect(projects.queryByRole("button", { name: "Remove Bench Models" })).toBeNull();
});

test("retrying a failed reload replaces the stale post-save error with the saved settings", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`PUT ${settingsPath}`]: () => {
      api.route(`GET ${settingsPath}`, { status: 503 });
      return { status: 204 };
    },
  });
  const { user, projects } = await openSettings();
  await user.click(await projects.findByRole("button", { name: "Remove Model Club" }));
  expect((await projects.findByRole("alert")).getAttribute("data-error")).toBe("reload_failed");
  api.route(`GET ${settingsPath}`, { body: { ...settings, communities: [] } });
  await user.click(projects.getByRole("button", { name: "Retry Discover settings" }));
  expect(await projects.findByRole("heading", { name: "Search providers" })).toBeTruthy();
  expect(projects.queryByRole("alert")?.textContent).toBeUndefined();
  expect(projects.queryByRole("button", { name: "Remove Model Club" })).toBeNull();
});

test.each([
  [422, "key_unverified"],
  [200, "save_failed"],
  [502, "save_failed"],
  [429, "rate_limited"],
] as const)(
  "failed replacement (%i) keeps the saved connection and the draft, and the key is absent from its alert",
  async (status, code) => {
    fakeApi({
      [`GET ${settingsPath}`]: { body: both },
      [`PUT ${settingsPath}`]: { status, body: { error: "Provider refused example-key" } },
    });
    const { user, row, open } = await openSettings();
    const dialog = await open("Tavily");
    await user.click(dialog.getByRole("button", { name: "Edit connection" }));
    expect(dialog.queryByLabelText("API key")).toBeNull();
    await user.click(dialog.getByRole("button", { name: "Replace key" }));
    await user.type(dialog.getByLabelText("API key"), "example-key");
    await user.click(dialog.getByRole("button", { name: "Test and save" }));
    const alert = await dialog.findByRole("alert");
    expect(alert.textContent).not.toContain("example-key"); // allow-text-assert: proves the draft key is absent from the alert
    expect(alert.getAttribute("data-error")).toBe(code);
    expect(dialog.getByLabelText("API key")).toHaveProperty("value", "example-key");
    await user.click(dialog.getByRole("button", { name: "Keep saved key" }));
    expect(dialog.queryByLabelText("API key")).toBeNull();
    await user.click(dialog.getByRole("button", { name: "Replace key" }));
    expect(dialog.getByLabelText("API key")).toHaveProperty("value", "");
    await user.click(dialog.getByRole("button", { name: "Cancel" }));
    expect(row("Tavily").getByText("Connected")).toBeTruthy();
    expect(row("Brave Search").getByText("Connected")).toBeTruthy();
  },
);

test("no supported providers leaves settings available for managing personal communities", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: { ...settings, providers: [] } },
  });
  const { projects } = await openSettings();
  expect(await projects.findByText("No web search providers are available.")).toBeTruthy();
  expect(projects.queryByRole("button", { name: "Test connection" })).toBeNull();
  expect(projects.getByRole("button", { name: "Remove Model Club" })).toBeTruthy();
});

test.each([401, 403, 404, 502, 503])(
  "unavailable bundled Projects (%i) leaves the rest of Settings in place without a Projects panel",
  async (status) => {
    let answer = () => {};
    const reply = new Promise<{ status: number }>((resolve) => {
      answer = () => resolve({ status });
    });
    const api = fakeApi({ [`GET ${settingsPath}`]: () => reply });
    window.history.replaceState(null, "", "/settings");
    render(<Settings />);
    const settled = waitForElementToBeRemoved(screen.getByRole("link", { name: "Library" }));
    answer();
    await settled;
    expect(Boolean(screen.queryByRole("region", { name: "Library" }))).toBe(false);
    expect(screen.getByRole("heading", { name: "Appearance" })).toBeTruthy();
    expect(api.navigations()).toEqual([]);
  },
);

test("an unexpected Discover settings error offers a retry", async () => {
  const api = fakeApi({ [`GET ${settingsPath}`]: { status: 500 } });
  const { user, projects } = await openSettings();
  expect(projects.getByText("Discover settings are unavailable.")).toBeTruthy();
  api.route(`GET ${settingsPath}`, { body: settings });
  await user.click(projects.getByRole("button", { name: "Retry Discover settings" }));
  expect(await projects.findByRole("heading", { name: "Search providers" })).toBeTruthy();
});

test("missing vault disables hosted credentials, not built-in search or community management", async () => {
  const api = fakeApi({
    ...installedEngines,
    [`GET ${settingsPath}`]: { body: { ...settings, credentials_available: false } },
    [`POST ${testPath}`]: { status: 204 },
  });
  const { projects, user, row, open } = await openSettings();
  expect(await projects.findByText("PROJECT_DISCOVER_KEY")).toBeTruthy();
  expect(projects.getByRole("link", { name: /set up discover/i }).getAttribute("href")).toBe(
    "https://github.com/burdick-dev/prism3d/blob/main/docs/guides/discover.md",
  );
  expect(row("Tavily").getByRole("button", { name: "Add" })).toHaveProperty("disabled", true);
  expect(projects.getByRole("button", { name: "Remove Model Club" })).toHaveProperty("disabled", false);
  await user.click(row("SearXNG").getByRole("button", { name: "Manage" }));
  const overview = within(projects.getByRole("region", { name: "Built-in search (SearXNG)" }));
  await user.click(overview.getByRole("button", { name: "Test connection" }));
  expect(await overview.findByText("Ready")).toBeTruthy();
  expect(nth(api.sent("POST", testPath), 0).body).toEqual({ provider: "searxng" });
  await user.click(overview.getByRole("button", { name: "Back to search providers" }));
  const dialog = await open("Brave Search");
  expect(dialog.getByRole("button", { name: "Test connection" })).toHaveProperty("disabled", true);
  expect(dialog.getByRole("button", { name: "Edit connection" })).toHaveProperty("disabled", true);
  expect(dialog.getByRole("button", { name: "Remove key" })).toHaveProperty("disabled", false);
});

test("a missing SearXNG installation links to setup instead of offering a retry", async () => {
  const api = fakeApi({ [`GET ${settingsPath}`]: { body: { ...settings, providers: [tavily] } } });
  const { projects, row } = await openSettings();
  expect(await projects.findByText(/at least one hosted provider/i)).toBeTruthy();
  expect(row("SearXNG").getByText(/not installed/i)).toBeTruthy();
  expect(row("SearXNG").getByRole("link", { name: /setup guide/i })).toBeTruthy();
  expect(row("SearXNG").queryByRole("button")).toBeNull();
  expect(api.sent("GET", enginesPath)).toEqual([]);
  expect(row("Tavily").getByRole("button", { name: "Add" })).toHaveProperty("disabled", false);
});

test("an installed SearXNG that fails its test can be retried without contacting hosted providers", async () => {
  const api = fakeApi({
    ...installedEngines,
    [`GET ${settingsPath}`]: { body: both },
    [`POST ${testPath}`]: { body: { unexpected: "A test must return 204" } },
  });
  const { user, row, projects } = await openSettings();
  await user.click(row("SearXNG").getByRole("button", { name: "Manage" }));
  const builtIn = within(projects.getByRole("region", { name: "Built-in search (SearXNG)" }));
  await user.click(builtIn.getByRole("button", { name: "Test connection" }));
  expect(await builtIn.findByText(/not responding/i)).toBeTruthy();
  expect(builtIn.queryByText(/not installed/i)).toBeNull();
  api.route(`POST ${testPath}`, { status: 204 });
  await user.click(builtIn.getByRole("button", { name: "Retry" }));
  expect(await builtIn.findByText("Ready")).toBeTruthy();
  await user.click(builtIn.getByRole("button", { name: "Back to search providers" }));
  expect(row("Brave Search").getByText("Connected")).toBeTruthy();
  expect(api.sent("POST", testPath).map(({ body }) => body)).toEqual([
    { provider: "searxng" },
    { provider: "searxng" },
  ]);
});

test("a SearXNG request limit does not imply the installation is down", async () => {
  fakeApi({
    ...installedEngines,
    [`GET ${settingsPath}`]: { body: both },
    [`POST ${testPath}`]: { status: 429 },
  });
  const { user, row, projects } = await openSettings();
  await user.click(row("SearXNG").getByRole("button", { name: "Manage" }));
  const builtIn = within(projects.getByRole("region", { name: "Built-in search (SearXNG)" }));
  await user.click(builtIn.getByRole("button", { name: "Test connection" }));
  expect((await builtIn.findByRole("alert")).getAttribute("data-error")).toBe("rate_limited");
  expect(builtIn.queryByText(/not responding/i)).toBeNull();
});

test("an optional provider uses its own help, terms and empty draft", async () => {
  const serper = {
    ...tavily,
    id: "serper",
    name: "Serper",
    key_url: "https://search.example/key",
    terms_url: "https://search.example/terms",
  };
  fakeApi({
    [`GET ${settingsPath}`]: { body: { ...settings, providers: [...settings.providers, serper] } },
  });
  const { user, open } = await openSettings();
  const draft = await open("Tavily", "Add");
  await user.type(draft.getByLabelText("API key"), "example");
  await user.click(draft.getByRole("button", { name: "Cancel" }));
  const dialog = await open("Serper", "Add");
  expect(dialog.getByLabelText("API key")).toHaveProperty("value", "");
  expect(dialog.getByText(/queries.*Serper/)).toBeTruthy();
  const key = dialog.getByRole<HTMLAnchorElement>("link", { name: "Get an API key" });
  expect(key.getAttribute("href")).toBe("https://search.example/key");
  expect(key.getAttribute("target")).toBe("_blank");
  expect(key.relList.contains("noreferrer")).toBe(true);
  expect(dialog.getByRole("link", { name: "Terms" }).getAttribute("href")).toBe("https://search.example/terms");
});

test("only a confirmed removal disconnects Tavily and leaves other providers and communities intact", async () => {
  let finish = () => {};
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: both },
    [`PUT ${settingsPath}`]: () =>
      new Promise((resolve) => {
        finish = () => {
          api.route(`GET ${settingsPath}`, { body: settings });
          resolve({ status: 204 });
        };
      }),
  });
  const { user, projects, row, open } = await openSettings();
  const dialog = await open("Tavily");
  await user.click(dialog.getByRole("button", { name: "Remove key" }));
  expect(dialog.getByRole("heading", { name: /remove.*Tavily/i })).toBeTruthy();
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(api.sent("PUT", settingsPath)).toEqual([]);
  const confirmed = await open("Tavily");
  await user.click(confirmed.getByRole("button", { name: "Remove key" }));
  const remove = confirmed.getByRole("button", { name: "Remove" });
  await user.click(remove);
  try {
    expect(projects.getByRole("heading", { name: "Discover communities" })).toBeTruthy();
    expect(remove).toHaveProperty("disabled", true);
    expect(confirmed.getByRole("button", { name: "Cancel" })).toHaveProperty("disabled", true);
  } finally {
    finish();
  }
  expect(await row("Tavily").findByRole("button", { name: "Add" })).toBeTruthy();
  expect(nth(api.sent("PUT", settingsPath), 0).body).toEqual({
    action: "remove_provider",
    provider: "tavily",
    connection_revision: "second",
  });
  expect(row("Brave Search").getByRole("button", { name: "Manage" })).toBeTruthy();
  expect(projects.getByText("Model Club")).toBeTruthy();
});

async function confirmRemoval({ user, open }: Awaited<ReturnType<typeof openSettings>>) {
  const dialog = await open("Tavily");
  await user.click(dialog.getByRole("button", { name: "Remove key" }));
  await user.click(dialog.getByRole("button", { name: "Remove" }));
}

test("removing a replaced key requires fresh confirmation of the new revision", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: both },
    [`PUT ${settingsPath}`]: { status: 409 },
  });
  const view = await openSettings();
  const { projects, row } = view;
  api.route(`GET ${settingsPath}`, {
    body: { ...both, providers: [savedBrave, { ...failedTavily, connection_revision: "third" }] },
  });
  await confirmRemoval(view);
  expect((await projects.findByRole("alert")).getAttribute("data-error")).toBe("connection_changed");
  expect(projects.queryByRole("dialog")).toBeNull();
  expect(row("Tavily").getByText("Not connected")).toBeTruthy();
  expect(api.sent("PUT", settingsPath).map(({ body }) => body)).toEqual([
    { action: "remove_provider", provider: "tavily", connection_revision: "second" },
  ]);

  api.route(`GET ${settingsPath}`, { body: settings });
  api.route(`PUT ${settingsPath}`, { status: 204 });
  await confirmRemoval(view);
  expect(await row("Tavily").findByText("Not added")).toBeTruthy();
  expect(nth(api.sent("PUT", settingsPath), 1).body).toEqual({
    action: "remove_provider",
    provider: "tavily",
    connection_revision: "third",
  });
});

test("a removal conflict with a failed refresh asks for a reload without claiming removal", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: both },
    [`PUT ${settingsPath}`]: { status: 409 },
  });
  const view = await openSettings();
  api.route(`GET ${settingsPath}`, { status: 500 });
  await confirmRemoval(view);
  const { projects } = view;
  expect((await projects.findByRole("alert")).getAttribute("data-error")).toBe("connection_changed_unread");
  expect(projects.queryByText(/key removed/i)).toBeNull();
  expect(projects.getByRole("button", { name: "Retry Discover settings" })).toBeTruthy();
});

test("a stale save warns and discards the draft before showing the current key", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`PUT ${settingsPath}`]: { status: 409 },
  });
  const { user, open, projects, row } = await openSettings();
  const dialog = await open("Tavily", "Add");
  await user.type(dialog.getByLabelText("API key"), "stale-draft");
  api.route(`GET ${settingsPath}`, { body: both });
  await user.click(dialog.getByRole("button", { name: "Test and save" }));
  expect((await projects.findByRole("alert")).getAttribute("data-error")).toBe("connection_changed");
  expect(projects.queryByRole("dialog")).toBeNull();
  expect(row("Tavily").getByText("Connected")).toBeTruthy();
  const current = await open("Tavily");
  await user.click(current.getByRole("button", { name: "Edit connection" }));
  await user.click(current.getByRole("button", { name: "Replace key" }));
  expect(current.getByLabelText("API key")).toHaveProperty("value", "");
});
