import { expect, test } from "bun:test";
import { render, screen, waitFor, waitForElementToBeRemoved, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { settings, settingsPath, testPath } from "../../projects/__tests__/fixtures";
import { Settings } from "../settings";

const connected = { state: "connected", checked_at: "2026-12-19T22:00:00Z" } as const;
const saved = { ...settings, status: connected };
const unsaved = { ...settings, provider: null, provider_revision: "2", has_api_key: false };

async function openSettings() {
  window.history.replaceState(null, "", "/settings?category=projects");
  const user = userEvent.setup();
  render(<Settings />);
  const projects = within(await screen.findByRole("region", { name: "Library" }));
  return { user, projects };
}

test("the Library category shows the provider and communities", async () => {
  fakeApi({ [`GET ${settingsPath}`]: { body: saved } });
  const { projects } = await openSettings();
  expect(await projects.findByText("Brave Search")).toBeTruthy();
  expect(projects.getByText("Connected")).toBeTruthy();
  expect(projects.queryByRole("combobox", { name: "Provider" })).toBeNull();
  expect(projects.queryByLabelText("Web search API key")).toBeNull();
  expect(projects.getByRole("heading", { name: "Discover communities" })).toBeTruthy();
  expect(projects.queryByRole("button", { name: /^Discover$/ })).toBeNull();
});

test("a different provider requires a fresh key and submits one validated save", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: saved },
    [`PUT ${settingsPath}`]: () => {
      api.route(`GET ${settingsPath}`, { body: { ...saved, provider: "another" } });
      return { status: 204 };
    },
  });
  const { user, projects } = await openSettings();
  await user.click(await projects.findByRole("button", { name: "Edit connection" }));
  const provider = projects.getByRole("combobox", { name: "Provider" });
  expect(document.activeElement === provider).toBe(true);
  expect(provider).toHaveProperty("value", "brave");
  await user.selectOptions(provider, "another");
  expect(projects.queryByRole("button", { name: "Keep saved key" })).toBeNull();
  const key = projects.getByLabelText<HTMLInputElement>("Web search API key");
  expect(key.value).toBe("");
  expect(key.type).toBe("password");
  expect(projects.getByRole("button", { name: "Test and save" })).toHaveProperty("disabled", true);
  await user.type(key, "replacement-example");

  await user.click(projects.getByRole("button", { name: "Test and save" }));
  const heading = await projects.findByRole("heading", { name: "Discover search" });
  expect(document.activeElement === heading).toBe(true);
  expect(projects.getByText("Other supported search")).toBeTruthy();
  expect(projects.queryByLabelText("Web search API key")).toBeNull();
  expect(api.sent("POST", testPath)).toHaveLength(0);
  expect(api.sent("PUT", settingsPath)[0].body).toEqual({
    action: "save_provider",
    provider: "another",
    api_key: "replacement-example",
  });
  expect(localStorage.length).toBe(0);
  expect(sessionStorage.length).toBe(0);
});

test("a saved test runs without fields and disables actions until the refresh completes", async () => {
  let finish = () => {};
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: { ...saved, status: { state: "not_connected" } } },
    [`POST ${testPath}`]: () =>
      new Promise((resolve) => {
        finish = () => {
          api.route(`GET ${settingsPath}`, { body: saved });
          resolve({ status: 204 });
        };
      }),
  });
  const { user, projects } = await openSettings();
  await user.click(await projects.findByRole("button", { name: "Test connection" }));
  try {
    expect(projects.getByText(/checking/i)).toBeTruthy();
    expect(projects.getByRole("button", { name: "Edit connection" })).toHaveProperty("disabled", true);
    expect(projects.queryByLabelText("Web search API key")).toBeNull();
  } finally {
    finish();
  }
  expect(await projects.findByText("Connected")).toBeTruthy();
  expect(api.sent("POST", testPath)[0].body).toEqual({ provider: "brave" });
  expect(api.sent("PUT", settingsPath)).toHaveLength(0);
});

test("removal requires confirmation and returns to setup without removing communities", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: saved },
    [`PUT ${settingsPath}`]: () => {
      api.route(`GET ${settingsPath}`, { body: unsaved });
      return { status: 204 };
    },
  });
  const { user, projects } = await openSettings();
  await user.click(await projects.findByRole("button", { name: "Remove key" }));
  const dialog = within(await projects.findByRole("alertdialog"));
  expect(dialog.getByText(/disables Discover search/i)).toBeTruthy();
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(projects.getByText("Connected")).toBeTruthy();
  expect(api.sent("PUT", settingsPath)).toHaveLength(0);

  await confirmRemoval(user, projects);
  expect(await projects.findByText("Key removed. Discover search is disabled.")).toBeTruthy();
  expect(projects.getByLabelText("Web search API key")).toHaveProperty("value", "");
  expect(document.activeElement === projects.getByRole("heading", { name: "Discover search" })).toBe(true);
  expect(api.sent("PUT", settingsPath)[0].body).toEqual({ action: "remove_provider", provider_revision: "1" });
  expect(projects.queryByRole("button", { name: "Remove key" })).toBeNull();
  expect(projects.getByText("Model Club")).toBeTruthy();
});

test("a same-provider replacement must be confirmed separately before removal", async () => {
  const replacement = { ...saved, provider_revision: "2" };
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: saved },
    [`PUT ${settingsPath}`]: () => {
      api.route(`GET ${settingsPath}`, { body: replacement });
      return { status: 409 };
    },
  });
  const { user, projects } = await openSettings();
  await confirmRemoval(user, projects);
  const dialog = within(projects.getByRole("alertdialog"));
  expect((await dialog.findByRole("alert")).textContent).toMatch(/saved Discover connection changed/i);
  expect(api.sent("PUT", settingsPath)[0].body).toEqual({ action: "remove_provider", provider_revision: "1" });

  // The conflict refresh loaded the replacement, but this dialog still confirms the old key.
  await user.click(dialog.getByRole("button", { name: "Remove key" }));
  expect((await dialog.findByRole("alert")).textContent).toMatch(/saved Discover connection changed/i);
  expect(api.sent("PUT", settingsPath)[1].body).toEqual({ action: "remove_provider", provider_revision: "1" });
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(projects.getByText("Connected")).toBeTruthy();

  api.route(`PUT ${settingsPath}`, () => {
    api.route(`GET ${settingsPath}`, { body: { ...unsaved, provider_revision: "3" } });
    return { status: 204 };
  });
  await confirmRemoval(user, projects);
  expect(await projects.findByLabelText("Web search API key")).toHaveProperty("value", "");
  expect(api.sent("PUT", settingsPath)[2].body).toEqual({ action: "remove_provider", provider_revision: "2" });
});

test("a removal conflict with a failed refresh asks for a reload without claiming the key was removed", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: saved },
    [`PUT ${settingsPath}`]: () => {
      api.route(`GET ${settingsPath}`, { status: 500 });
      return { status: 409 };
    },
  });
  const { user, projects } = await openSettings();
  await confirmRemoval(user, projects);
  const dialog = within(projects.getByRole("alertdialog"));
  expect((await dialog.findByRole("alert")).textContent).toMatch(/reload this page/i);
  expect(projects.queryByText(/key removed/i)).toBeNull();
});

async function confirmRemoval(user: ReturnType<typeof userEvent.setup>, projects: ReturnType<typeof within>) {
  await user.click(await projects.findByRole("button", { name: "Remove key" }));
  const dialog = within(await projects.findByRole("alertdialog"));
  await user.click(dialog.getByRole("button", { name: "Remove key" }));
}

test("an unreadable saved key still requires Edit and Replace", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: { ...settings, key_needs_replacement: true } },
  });
  const { user, projects } = await openSettings();
  expect(await projects.findByText(/saved API key needs to be replaced/i)).toBeTruthy();
  expect(projects.queryByLabelText("Web search API key")).toBeNull();
  await user.click(projects.getByRole("button", { name: "Edit connection" }));
  expect(projects.queryByLabelText("Web search API key")).toBeNull();
  expect(projects.getByRole("button", { name: "Test and save" })).toHaveProperty("disabled", true);
  await user.click(projects.getByRole("button", { name: "Replace key" }));
  expect(projects.getByLabelText("Web search API key")).toHaveProperty("value", "");
});

test("keeping the saved key clears the replacement and tests without writing", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: saved },
    [`POST ${testPath}`]: { status: 204 },
  });
  const { user, projects } = await openSettings();
  await user.click(await projects.findByRole("button", { name: "Edit connection" }));
  expect(projects.getByText(/saved key will be kept/i)).toBeTruthy();
  await user.click(projects.getByRole("button", { name: "Replace key" }));
  const key = projects.getByLabelText("Web search API key");
  expect(document.activeElement === key).toBe(true);
  await user.type(key, "discarded-example");
  await user.click(projects.getByRole("button", { name: "Keep saved key" }));
  expect(projects.queryByLabelText("Web search API key")).toBeNull();
  expect(document.activeElement === projects.getByRole("button", { name: "Replace key" })).toBe(true);
  await user.click(projects.getByRole("button", { name: "Replace key" }));
  expect(projects.getByLabelText("Web search API key")).toHaveProperty("value", "");
  await user.click(projects.getByRole("button", { name: "Keep saved key" }));
  await user.click(projects.getByRole("button", { name: "Test and save" }));
  expect(await projects.findByText("Connected")).toBeTruthy();
  expect(api.sent("POST", testPath)[0].body).toEqual({ provider: "brave" });
  expect(api.sent("PUT", settingsPath)).toHaveLength(0);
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
  expect(projects.getByText("Brave Search")).toBeTruthy();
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
  await confirmRemoval(user, projects);
  expect((await projects.findByRole("alert")).textContent).toMatch(/saved, but could not be reloaded/i);
  api.route(`GET ${settingsPath}`, { body: unsaved });
  await user.click(projects.getByRole("button", { name: "Retry Discover settings" }));
  expect(await projects.findByLabelText("Web search API key")).toHaveProperty("value", "");
  expect(projects.queryByRole("alert")?.textContent).toBeUndefined();
  expect(projects.queryByRole("button", { name: "Remove key" })).toBeNull();
});

test("a failed replacement keeps the old connection, and Cancel discards the private draft", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: saved },
    [`PUT ${settingsPath}`]: { status: 502, body: { error: "Provider refused example-key" } },
  });
  const { user, projects } = await openSettings();
  await user.click(await projects.findByRole("button", { name: "Edit connection" }));
  await user.click(projects.getByRole("button", { name: "Replace key" }));
  const key = projects.getByLabelText("Web search API key");
  await user.type(key, "example-key");
  await user.click(projects.getByRole("button", { name: "Test and save" }));
  expect((await projects.findByRole("alert")).textContent).not.toContain("example-key");
  expect(key).toHaveProperty("value", "example-key");
  expect(projects.getByRole("heading", { name: "Edit Discover search" })).toBeTruthy();
  await user.click(projects.getByRole("button", { name: "Cancel" }));
  expect(projects.queryByLabelText("Web search API key")).toBeNull();
  expect(projects.queryByRole("alert")).toBeNull();
  expect(projects.getByText("Connected")).toBeTruthy();
  expect(projects.getByText("Brave Search")).toBeTruthy();
  expect(document.activeElement === projects.getByRole("heading", { name: "Discover search" })).toBe(true);
  await user.click(projects.getByRole("button", { name: "Edit connection" }));
  await user.click(projects.getByRole("button", { name: "Replace key" }));
  expect(projects.getByLabelText("Web search API key")).toHaveProperty("value", "");
  expect(api.sent("PUT", settingsPath)).toHaveLength(1);
});

test("setting up Discover sends a key only through the validated save", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: unsaved },
    [`PUT ${settingsPath}`]: () => {
      api.route(`GET ${settingsPath}`, { body: saved });
      return { status: 204 };
    },
  });
  const { user, projects } = await openSettings();
  const key = await projects.findByLabelText("Web search API key");
  const action = projects.getByRole("button", { name: "Test and save" });
  expect(action).toHaveProperty("disabled", true);
  expect(projects.queryByRole("button", { name: "Test connection" })).toBeNull();
  await user.type(key, "example-key");
  expect(api.sent("PUT", settingsPath)).toHaveLength(0);
  await user.click(action);
  expect(await projects.findByText("Connected")).toBeTruthy();
  const heading = projects.getByRole("heading", { name: "Discover search", description: /Status Connected/ });
  expect(document.activeElement).toBe(heading);
  expect(projects.queryByLabelText("Web search API key")).toBeNull();
  expect(api.sent("PUT", settingsPath)[0].body).toEqual({
    action: "save_provider",
    provider: "brave",
    api_key: "example-key",
  });
  expect(api.sent("POST", testPath)).toHaveLength(0);
});

test.each([422, 200])("a provider save without a 204 does not clear the key draft (%i)", async (status) => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: unsaved },
    [`PUT ${settingsPath}`]: { status },
  });
  const { user, projects } = await openSettings();
  const key = await projects.findByLabelText("Web search API key");
  await user.type(key, "example-key");
  await user.click(projects.getByRole("button", { name: "Test and save" }));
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
  expect(await projects.findByText("Brave Search")).toBeTruthy();
});

test("a disabled API key field points the operator to the encryption-key setup guide", async () => {
  fakeApi({ [`GET ${settingsPath}`]: { body: { ...unsaved, credentials_available: false } } });
  const { projects } = await openSettings();
  expect(await projects.findByLabelText("Web search API key")).toHaveProperty("disabled", true);
  expect(projects.getByText("PROJECT_DISCOVER_KEY")).toBeTruthy();
  expect(projects.getByRole("link", { name: /set up discover/i }).getAttribute("href")).toBe(
    "https://github.com/burdick-dev/prism3d/blob/main/docs/guides/discover.md",
  );
});

test("a saved test failure displays the refreshed reason without opening fields", async () => {
  const reason = "The provider refused your API key.";
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: saved },
    [`POST ${testPath}`]: () => {
      api.route(`GET ${settingsPath}`, {
        body: { ...saved, status: { state: "not_connected", reason, checked_at: "2026-12-19T23:00:00Z" } },
      });
      return { status: 422 };
    },
  });
  const { user, projects } = await openSettings();
  await user.click(await projects.findByRole("button", { name: "Test connection" }));
  expect(await projects.findByText("Not connected")).toBeTruthy();
  expect(await projects.findByText(/The provider refused your API key/)).toBeTruthy();
  expect(projects.getByRole("time").getAttribute("datetime")).toBe("2026-12-19T23:00:00Z");
  expect(projects.getByRole("button", { name: "Edit connection" })).toHaveProperty("disabled", false);
  expect(projects.queryByLabelText("Web search API key")).toBeNull();
  expect(api.sent("PUT", settingsPath)).toHaveLength(0);
});

test("an unexpected test response does not overwrite the saved health", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: saved },
    [`POST ${testPath}`]: { body: { unexpected: "A test must return 204" } },
  });
  const { user, projects } = await openSettings();
  await user.click(await projects.findByRole("button", { name: "Test connection" }));
  await projects.findByText(/could not test the connection/i);
  expect(projects.getByText("Connected")).toBeTruthy();
  expect(projects.getByRole("time").getAttribute("datetime")).toBe(connected.checked_at);
});

test("a rate-limited connection test leaves the saved status and last check unchanged", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: saved },
    [`POST ${testPath}`]: { status: 429 },
  });
  const { user, projects } = await openSettings();
  await user.click(await projects.findByRole("button", { name: "Test connection" }));

  expect((await projects.findByRole("alert")).textContent).toMatch(/request limit.*try again later/i);
  expect(projects.getByText("Connected")).toBeTruthy();
  expect(projects.getByRole("time").getAttribute("datetime")).toBe(connected.checked_at);
  expect(projects.queryByText("Not connected")).toBeNull();
  expect(projects.queryByLabelText("Web search API key")).toBeNull();

  api.route(`POST ${testPath}`, { status: 204 });
  await user.click(projects.getByRole("button", { name: "Test connection" }));
  expect(await projects.findByText("Connected")).toBeTruthy();
  expect(projects.queryByRole("alert")).toBeNull();
});

test("a rate-limited check in Edit keeps the saved key without closing the form", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: saved },
    [`POST ${testPath}`]: { status: 429 },
  });
  const { user, projects } = await openSettings();
  await user.click(await projects.findByRole("button", { name: "Edit connection" }));
  await user.click(projects.getByRole("button", { name: "Test and save" }));

  expect((await projects.findByRole("alert")).textContent).toMatch(/request limit.*try again later/i);
  expect(projects.getByRole("heading", { name: "Edit Discover search" })).toBeTruthy();
  expect(projects.getByText(/saved key will be kept/i)).toBeTruthy();
  expect(projects.queryByLabelText("Web search API key")).toBeNull();
  expect(api.sent("PUT", settingsPath)).toHaveLength(0);

  await user.click(projects.getByRole("button", { name: "Cancel" }));
  expect(projects.getByText("Connected")).toBeTruthy();
  expect(projects.queryByRole("alert")).toBeNull();
});

test("a failed check in Edit does not replace the unchanged saved status", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: saved },
    [`POST ${testPath}`]: { status: 500 },
  });
  const { user, projects } = await openSettings();
  await user.click(await projects.findByRole("button", { name: "Edit connection" }));
  await user.click(projects.getByRole("button", { name: "Test and save" }));

  expect((await projects.findByRole("alert")).textContent).toMatch(/could not test the connection/i);
  expect(projects.getByRole("heading", { name: "Edit Discover search" })).toBeTruthy();
  expect(projects.queryByLabelText("Web search API key")).toBeNull();

  await user.click(projects.getByRole("button", { name: "Cancel" }));
  expect(projects.getByText("Connected")).toBeTruthy();
  expect(projects.getByRole("time").getAttribute("datetime")).toBe(connected.checked_at);
  expect(projects.queryByRole("alert")).toBeNull();
});

test.each(["unchanged health", "same-provider replacement", "failed refresh"])(
  "a passed test reports separately from saved status after %s",
  async (scenario) => {
    const unchecked = {
      ...saved,
      status: { state: "not_connected", reason: "The saved connection has not been checked." },
    };
    const api = fakeApi({
      [`GET ${settingsPath}`]: { body: unchecked },
      [`POST ${testPath}`]: () => {
        if (scenario === "same-provider replacement") {
          api.route(`GET ${settingsPath}`, { body: { ...unchecked, provider_revision: "2" } });
        } else if (scenario === "failed refresh") {
          api.route(`GET ${settingsPath}`, { status: 500 });
        }
        return { status: 204 };
      },
    });
    const { user, projects } = await openSettings();
    await user.click(await projects.findByRole("button", { name: "Test connection" }));

    await projects.findByText("Connection test passed.");
    expect(projects.queryByText("Connected") === null).toBe(true);
    expect(projects.getByText("Not connected")).toBeTruthy();
    expect(projects.queryByRole("time")).toBeNull();
    expect(projects.getByRole("heading", { name: "Discover communities" })).toBeTruthy();
  },
);

test("provider key help and terms follow the selected provider", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: { ...settings, provider: null, has_api_key: false } },
  });
  const { user, projects } = await openSettings();
  const provider = await projects.findByRole<HTMLSelectElement>("combobox", { name: "Provider" });
  expect(provider.value).toBe("brave");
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
  await confirmRemoval(user, projects);
  try {
    expect(projects.getByRole("heading", { name: "Discover communities" })).toBeTruthy();
    expect(remove).toHaveProperty("disabled", true);
    expect(projects.getByRole("button", { name: "Edit connection" })).toHaveProperty("disabled", true);
  } finally {
    finish();
  }
  expect(await projects.findByText("Key removed. Discover search is disabled.")).toBeTruthy();
  expect(projects.getByRole("combobox", { name: "Provider" })).toHaveProperty("disabled", false);
});
