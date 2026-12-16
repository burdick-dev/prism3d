import { expect, test } from "bun:test";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { settings, settingsPath, testPath } from "../../projects/__tests__/fixtures";
import { Settings } from "../settings";

function openSettings() {
  window.history.replaceState(null, "", "/settings");
  const user = userEvent.setup();
  render(<Settings />);
  const projects = within(screen.getByRole("region", { name: "Projects" }));
  return { user, projects };
}

const custom = [{ domain: "models.example", name: "Model Club" }];

test("tests a replacement without saving it, then saves only the chosen provider and key", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${testPath}`]: { status: 204 },
    [`PUT ${settingsPath}`]: () => {
      api.route(`GET ${settingsPath}`, { body: { ...settings, provider: "another" } });
      return { status: 204 };
    },
  });
  const { user, projects } = openSettings();
  expect(api.sent("GET", settingsPath)).toHaveLength(0);
  await user.click(projects.getByRole("button", { name: "Discover" }));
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
    provider: "another",
    api_key: "replacement-example",
    custom_communities: custom,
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
  const { user, projects } = openSettings();
  await user.click(projects.getByRole("button", { name: "Discover" }));
  await user.click(await projects.findByRole("button", { name: "Test connection" }));
  expect(await projects.findByText(/connection test passed/i)).toBeTruthy();
  expect(api.sent("POST", testPath)[0].body).toEqual({ provider: "brave" });
  await user.click(projects.getByRole("button", { name: "Remove key" }));
  expect(await projects.findByText("Key removed. Discover search is disabled.")).toBeTruthy();
  expect(projects.getByRole<HTMLSelectElement>("combobox", { name: "Provider" }).value).toBe("");
  expect(api.sent("PUT", settingsPath)[0].body).toEqual({ provider: null, custom_communities: custom });
  expect(projects.getByText("Model Club")).toBeTruthy();
});

test("personal community changes leave the saved provider and key alone", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`PUT ${settingsPath}`]: ({ body }) => {
      const { custom_communities } = body as { custom_communities: typeof custom };
      api.route(`GET ${settingsPath}`, {
        body: {
          ...settings,
          communities: [
            settings.communities[0],
            ...custom_communities.map((community) => ({ ...community, custom: true })),
          ],
        },
      });
      return { status: 204 };
    },
  });
  const { user, projects } = openSettings();
  await user.click(projects.getByRole("button", { name: "Discover" }));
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
    provider: "brave",
    custom_communities: [...custom, { domain: "bench.example", name: "Bench Models" }],
  });
  await user.click(projects.getByRole("button", { name: "Remove Model Club" }));
  await waitFor(() => expect(projects.queryByRole("button", { name: "Remove Model Club" })).toBeNull());
  expect(api.sent("PUT", settingsPath)[1].body).toEqual({
    provider: "brave",
    custom_communities: [{ domain: "bench.example", name: "Bench Models" }],
  });
});

test("provider failures keep the entered key private and do not report success", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${testPath}`]: { status: 502, body: { error: "Provider refused example-key" } },
  });
  const { user, projects } = openSettings();
  await user.click(projects.getByRole("button", { name: "Discover" }));
  await user.type(await projects.findByLabelText("Web search API key"), "example-key");
  await user.click(projects.getByRole("button", { name: "Test connection" }));
  expect((await projects.findByRole("alert")).textContent).not.toContain("example-key");
  expect(projects.queryByText(/connection test passed/i)).toBeNull();
  expect(api.sent("PUT", settingsPath)).toHaveLength(0);
});

test("no supported providers leaves settings available for managing personal communities", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: { ...settings, providers: [], provider: null, has_api_key: false } },
  });
  const { user, projects } = openSettings();
  await user.click(projects.getByRole("button", { name: "Discover" }));
  expect(await projects.findByText("No web search providers are available.")).toBeTruthy();
  expect(projects.queryByRole("button", { name: "Test connection" })).toBeNull();
  expect(projects.getByRole("button", { name: "Remove Model Club" })).toBeTruthy();
});

test("unavailable bundled Projects does not redirect Prism3D Settings", async () => {
  const api = fakeApi({ [`GET ${settingsPath}`]: { status: 403 } });
  const { user, projects } = openSettings();
  await user.click(projects.getByRole("button", { name: "Discover" }));
  expect(await projects.findByText(/projects settings are unavailable/i)).toBeTruthy();
  expect(api.navigations()).toEqual([]);
});

test("a non-204 connection response does not report success", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`POST ${testPath}`]: { body: { unexpected: "A test must return 204" } },
  });
  const { user, projects } = openSettings();
  await user.click(projects.getByRole("button", { name: "Discover" }));
  await user.click(await projects.findByRole("button", { name: "Test connection" }));
  expect((await projects.findByRole("alert")).textContent).toMatch(/could not test/i);
  expect(projects.queryByText(/connection test passed/i)).toBeNull();
});

test("provider key help and terms follow the selected provider", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: { ...settings, provider: null, has_api_key: false } },
  });
  const { user, projects } = openSettings();
  await user.click(projects.getByRole("button", { name: "Discover" }));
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

test("in-flight changes cannot be lost by closing and reopening the settings editor", async () => {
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
  const { user, projects } = openSettings();
  const disclosure = projects.getByRole("button", { name: "Discover" });
  await user.click(disclosure);
  await user.click(await projects.findByRole("button", { name: "Remove key" }));
  try {
    await user.click(disclosure);
    expect(disclosure.getAttribute("aria-expanded")).toBe("true");
  } finally {
    finish();
  }
  expect(await projects.findByText("Key removed. Discover search is disabled.")).toBeTruthy();
});
