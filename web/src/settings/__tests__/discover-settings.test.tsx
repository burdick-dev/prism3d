import { expect, test } from "bun:test";
import { render, screen, waitFor, waitForElementToBeRemoved, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { settings, settingsPath, testPath } from "../../projects/__tests__/fixtures";
import { Settings } from "../settings";

async function openSettings() {
  window.history.replaceState(null, "", "/settings?category=projects");
  const user = userEvent.setup();
  render(<Settings />);
  const projects = within(await screen.findByRole("region", { name: "Projects" }));
  return { user, projects };
}

test("the Projects category shows the provider and communities", async () => {
  fakeApi({ [`GET ${settingsPath}`]: { body: settings } });
  const { projects } = await openSettings();
  expect(await projects.findByRole("combobox", { name: "Provider" })).toBeTruthy();
  expect(projects.getByRole("heading", { name: "Discover communities" })).toBeTruthy();
  expect(projects.queryByRole("button", { name: /^Discover$/ })).toBeNull();
});

test("tests a replacement without saving it, then saves only the chosen provider and key", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${testPath}`]: { status: 204 },
    [`PUT ${settingsPath}`]: () => {
      api.route(`GET ${settingsPath}`, { body: { ...settings, provider: "another" } });
      return { status: 204 };
    },
  });
  const { user, projects } = await openSettings();
  const provider = await projects.findByRole("combobox", { name: "Provider" });
  await user.selectOptions(provider, "another");
  const key = projects.getByLabelText<HTMLInputElement>("Web search API key");
  expect(key.value).toBe("");
  expect(key.type).toBe("password");
  await user.type(key, "replacement-example");
  await user.click(projects.getByRole("button", { name: "Test connection" }));
  expect(await projects.findByText(/connection test passed/i)).toBeTruthy();
  expect(api.sent("POST", testPath)[0].body).toEqual({ provider: "another", api_key: "replacement-example" });
  expect(api.sent("PUT", settingsPath)).toHaveLength(0);

  await user.click(projects.getByRole("button", { name: "Save settings" }));
  expect(await projects.findByText("Key saved")).toBeTruthy();
  expect(projects.getByLabelText<HTMLInputElement>("Web search API key").value).toBe("");
  expect(api.sent("PUT", settingsPath)[0].body).toEqual({
    action: "save_provider",
    provider: "another",
    api_key: "replacement-example",
  });
  expect(localStorage.length).toBe(0);
  expect(sessionStorage.length).toBe(0);
});

test("test with a saved key omits the key, and removal disables the provider without removing communities", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${testPath}`]: { status: 204 },
    [`PUT ${settingsPath}`]: () => {
      api.route(`GET ${settingsPath}`, { body: { ...settings, provider: null, has_api_key: false } });
      return { status: 204 };
    },
  });
  const { user, projects } = await openSettings();
  await user.click(await projects.findByRole("button", { name: "Test connection" }));
  expect(await projects.findByText(/connection test passed/i)).toBeTruthy();
  expect(api.sent("POST", testPath)[0].body).toEqual({ provider: "brave" });
  const remove = projects.getByRole("button", { name: "Remove key" });
  expect(projects.queryByRole("option", { name: "Disabled" })).toBeNull();
  expect(remove.getAttribute("aria-describedby")).toBe(
    projects.getByText(/removing the key disables Discover search/i).id,
  );
  await user.click(remove);
  expect(await projects.findByText("Key removed. Discover search is disabled.")).toBeTruthy();
  expect(projects.getByRole<HTMLSelectElement>("combobox", { name: "Provider" }).value).toBe("");
  expect(api.sent("PUT", settingsPath)[0].body).toEqual({ action: "remove_provider" });
  expect(projects.getByRole("option", { name: "Disabled" })).toHaveProperty("disabled", true);
  expect(projects.queryByRole("button", { name: "Remove key" })).toBeNull();
  expect(projects.getByText("Model Club")).toBeTruthy();
});

test("a key that needs replacement cannot be reused for a connection test", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: { ...settings, key_needs_replacement: true } },
    [`POST ${testPath}`]: { status: 204 },
  });
  const { user, projects } = await openSettings();
  const key = await projects.findByLabelText("Web search API key");
  expect(projects.getByText(/saved API key needs to be replaced/i)).toBeTruthy();
  expect(projects.queryByText("Key saved")).toBeNull();
  const testConnection = projects.getByRole("button", { name: "Test connection" });
  expect(testConnection).toHaveProperty("disabled", true);
  expect(projects.getByRole("button", { name: "Save settings" })).toHaveProperty("disabled", true);
  await user.type(key, "new-example");
  await user.click(testConnection);
  expect(await projects.findByText(/connection test passed/i)).toBeTruthy();
  expect(api.sent("POST", testPath)[0].body).toEqual({ provider: "brave", api_key: "new-example" });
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
  expect(api.sent("PUT", settingsPath)[0].body).toEqual({
    action: "add_community",
    community: { domain: "bench.example", name: "Bench Models" },
  });
  api.route(`PUT ${settingsPath}`, () => {
    api.route(`GET ${settingsPath}`, { body: { ...settings, communities: [settings.communities[0], bench] } });
    return { status: 204 };
  });
  await user.click(projects.getByRole("button", { name: "Remove Model Club" }));
  await waitFor(() => expect(projects.queryByRole("button", { name: "Remove Model Club" })).toBeNull());
  expect(api.sent("PUT", settingsPath)[1].body).toEqual({
    action: "remove_community",
    domain: "models.example",
  });
  expect(projects.getByText("Key saved")).toBeTruthy();
});

test.each([
  [409, /already a Discover community/i],
  [422, /check the name and domain/i],
] as const)("a rejected community add (%i) preserves the draft for correction", async (status, message) => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`PUT ${settingsPath}`]: { status },
  });
  const { user, projects } = await openSettings();
  await user.type(await projects.findByLabelText("Name"), "Bench Models");
  await user.type(projects.getByLabelText("Domain"), "bench.example");
  await user.click(projects.getByRole("button", { name: "Add community" }));
  expect((await projects.findByRole("alert")).textContent).toMatch(message);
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
  await user.click(await projects.findByRole("button", { name: "Remove key" }));
  expect((await projects.findByRole("alert")).textContent).toMatch(/saved, but could not be reloaded/i);
  api.route(`GET ${settingsPath}`, { body: { ...settings, provider: null, has_api_key: false } });
  await user.click(projects.getByRole("button", { name: "Retry Projects settings" }));
  expect(await projects.findByRole("combobox", { name: "Provider" })).toHaveProperty("value", "");
  expect(projects.queryByRole("alert")?.textContent).toBeUndefined();
  expect(projects.queryByRole("button", { name: "Remove key" })).toBeNull();
});

test("provider failures keep the entered key private and do not report success", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${testPath}`]: { status: 502, body: { error: "Provider refused example-key" } },
  });
  const { user, projects } = await openSettings();
  await user.type(await projects.findByLabelText("Web search API key"), "example-key");
  await user.click(projects.getByRole("button", { name: "Test connection" }));
  expect((await projects.findByRole("alert")).textContent).not.toContain("example-key");
  expect(projects.queryByText(/connection test passed/i)).toBeNull();
  expect(api.sent("PUT", settingsPath)).toHaveLength(0);
});

test.each([422, 200])("a provider save without a 204 does not clear the key draft (%i)", async (status) => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`PUT ${settingsPath}`]: { status },
  });
  const { user, projects } = await openSettings();
  const key = await projects.findByLabelText("Web search API key");
  await user.type(key, "example-key");
  await user.click(projects.getByRole("button", { name: "Save settings" }));
  expect((await projects.findByRole("alert")).textContent).toMatch(/could not save/i);
  expect(key).toHaveProperty("value", "example-key");
});

test("no supported providers leaves settings available for managing personal communities", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: { ...settings, providers: [], provider: null, has_api_key: false } },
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
    const settled = waitForElementToBeRemoved(screen.getByRole("link", { name: "Projects" }));
    answer();
    await settled;
    expect(Boolean(screen.queryByRole("region", { name: "Projects" }))).toBe(false);
    expect(screen.getByRole("heading", { name: "Appearance" })).toBeTruthy();
    expect(api.navigations()).toEqual([]);
  },
);

test("an unexpected Projects settings error offers a retry", async () => {
  const api = fakeApi({ [`GET ${settingsPath}`]: { status: 500 } });
  const { user, projects } = await openSettings();
  expect(projects.getByText("Projects settings are unavailable.")).toBeTruthy();
  api.route(`GET ${settingsPath}`, { body: settings });
  await user.click(projects.getByRole("button", { name: "Retry Projects settings" }));
  expect(await projects.findByRole("combobox", { name: "Provider" })).toBeTruthy();
});

test("a disabled API key field points the operator to the encryption-key setup guide", async () => {
  fakeApi({ [`GET ${settingsPath}`]: { body: { ...settings, credentials_available: false } } });
  const { projects } = await openSettings();
  expect(await projects.findByLabelText("Web search API key")).toHaveProperty("disabled", true);
  expect(projects.getByText("PROJECT_DISCOVER_KEY")).toBeTruthy();
  expect(projects.getByRole("link", { name: /set up projects discover/i }).getAttribute("href")).toBe(
    "https://github.com/burdick-dev/prism3d/blob/main/docs/guides/discover.md",
  );
});

test("a non-204 connection response does not report success", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${testPath}`]: { body: { unexpected: "A test must return 204" } },
  });
  const { user, projects } = await openSettings();
  await user.click(await projects.findByRole("button", { name: "Test connection" }));
  expect((await projects.findByRole("alert")).textContent).toMatch(/could not test/i);
  expect(projects.queryByText(/connection test passed/i)).toBeNull();
});

test("provider key help and terms follow the selected provider", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: { ...settings, provider: null, has_api_key: false } },
  });
  const { user, projects } = await openSettings();
  const provider = await projects.findByRole<HTMLSelectElement>("combobox", { name: "Provider" });
  expect(provider.value).toBe("");
  expect(projects.queryByRole("link", { name: "Get an API key" })).toBeNull();
  await user.selectOptions(provider, "another");
  expect(projects.getByText(/queries.*Other supported search/)).toBeTruthy();
  const key = projects.getByRole("link", { name: "Get an API key" });
  expect(key.getAttribute("href")).toBe("https://search.example/key");
  expect(key.getAttribute("target")).toBe("_blank");
  expect(key.getAttribute("rel")).toContain("noreferrer");
  expect(projects.getByRole("link", { name: "Terms" }).getAttribute("href")).toBe("https://search.example/terms");
});

test("settings stay visible and block edits while removing a key", async () => {
  let finish = () => {};
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`PUT ${settingsPath}`]: () =>
      new Promise((resolve) => {
        finish = () => {
          api.route(`GET ${settingsPath}`, { body: { ...settings, provider: null, has_api_key: false } });
          resolve({ status: 204 });
        };
      }),
  });
  const { user, projects } = await openSettings();
  const remove = await projects.findByRole("button", { name: "Remove key" });
  await user.click(remove);
  try {
    expect(projects.getByRole("heading", { name: "Discover communities" })).toBeTruthy();
    expect(remove).toHaveProperty("disabled", true);
    expect(projects.getByRole("combobox", { name: "Provider" })).toHaveProperty("disabled", true);
  } finally {
    finish();
  }
  expect(await projects.findByText("Key removed. Discover search is disabled.")).toBeTruthy();
  expect(projects.getByRole("combobox", { name: "Provider" })).toHaveProperty("disabled", false);
});
