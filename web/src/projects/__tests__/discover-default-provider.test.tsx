import { expect, test } from "bun:test";
import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { ProjectsApp } from "../app";
import type { DiscoverSettings } from "../data/api";
import {
  brave,
  configuredEngines,
  emptyPage,
  enginesPath,
  searchPath,
  searxng,
  settings,
  settingsPath,
} from "./fixtures";
import { chooseProvider, providerPicker } from "./provider-picker";

function open(overrides: Partial<DiscoverSettings> = { default_provider: "brave" }) {
  const api = fakeApi({
    ...configuredEngines,
    [`GET ${settingsPath}`]: { body: { ...settings, ...overrides } },
    [`POST ${searchPath}`]: { body: emptyPage },
  });
  const user = userEvent.setup();
  window.history.replaceState(null, "", "/library/discover");
  render(<ProjectsApp />);
  return { api, user };
}

test("a fresh visit uses the saved default without searching and switching never writes settings", async () => {
  const { api, user } = open();
  const input = await screen.findByRole<HTMLInputElement>("searchbox");
  expect(providerPicker().value).toBe("brave");
  expect(screen.getByRole("option", { name: "Brave Search · Your default" })).toBeTruthy();
  await user.type(input, "clip");
  await user.click(screen.getByRole("button", { name: "Model Club" }));
  await chooseProvider(user, "SearXNG");
  expect(providerPicker().value).toBe("searxng");
  expect(screen.queryByRole("radio")).toBeNull();
  expect(screen.queryByRole("button", { name: "Done" })).toBeNull();
  expect(api.sent("POST", searchPath)).toEqual([]);
  expect(api.sent("PUT", settingsPath)).toEqual([]);
  await user.click(screen.getByRole("button", { name: "Search" }));
  expect(await screen.findByText("SearXNG: “clip”")).toBeTruthy();
  expect(nth(api.sent("POST", searchPath), 0).body).toEqual({
    provider: "searxng",
    query: "clip",
    domains: ["printables.com"],
  });
});

test("returning to Discover rereads the saved default instead of reusing the previous visit's choice", async () => {
  const { api, user } = open();
  await screen.findByRole("option", { name: "Brave Search · Your default" });
  await user.click(screen.getByRole("link", { name: "Projects" }));
  api.route(`GET ${settingsPath}`, { body: { ...settings, default_provider: "searxng" } });
  await user.click(screen.getByRole("link", { name: "Discover" }));
  expect(await screen.findByRole("option", { name: "SearXNG · Your default" })).toBeTruthy();
  expect(providerPicker().value).toBe("searxng");
  expect(api.sent("POST", searchPath)).toEqual([]);
});

test("a saved hosted default doesn't wait for the SearXNG catalog", async () => {
  const { api, user } = open();
  const engines = Promise.withResolvers<{ body: { available: string[]; selected: string[] } }>();
  api.route(`GET ${enginesPath}`, () => engines.promise);
  const input = await screen.findByRole("searchbox");
  expect(screen.getByRole("option", { name: "SearXNG · Checking engines…" })).toHaveProperty("disabled", true);
  await user.type(input, "clip{Enter}");
  expect(await screen.findByText("Brave Search: “clip”")).toBeTruthy();
  await act(async () => engines.resolve({ body: { available: ["Engine one"], selected: ["Engine one"] } }));
  expect(screen.getByRole("option", { name: "SearXNG" })).toHaveProperty("disabled", false);
});

test.each([
  { providers: [searxng] },
  { providers: [searxng, { ...brave, has_api_key: false }] },
  { providers: [searxng, { ...brave, key_refused: true }] },
])("a saved hosted default without a usable connection blocks searching but keeps the draft", async ({ providers }) => {
  const { api, user } = open({ default_provider: "brave", providers: [...providers] });
  expect(await screen.findByRole("heading", { name: "Your default provider can’t be used" })).toBeTruthy();
  expect(providerPicker().value).toBe("brave");
  expect(screen.getByRole("option", { name: "Brave Search · Setup needed" })).toHaveProperty("disabled", true);
  expect(screen.getByRole("link", { name: "Open search settings" }).getAttribute("href")).toBe(
    "/settings?category=projects#discover-default-provider",
  );
  const input = screen.getByRole<HTMLInputElement>("searchbox");
  await user.type(input, "clip{Enter}");
  await user.click(screen.getByRole("button", { name: "Model Club" }));
  expect(screen.getByRole("button", { name: "Search" })).toHaveProperty("disabled", true);
  expect(api.sent("POST", searchPath)).toEqual([]);
  await user.click(screen.getByRole("button", { name: "Switch provider" }));
  expect(document.activeElement).toBe(providerPicker());
  await chooseProvider(user, "SearXNG");
  expect(input.value).toBe("clip");
  expect(screen.getByRole("button", { name: "Model Club", pressed: false })).toBeTruthy();
  expect(api.sent("POST", searchPath)).toEqual([]);
});

test.each([
  ["searxng", "SearXNG"],
  [null, "Brave Search"],
] as const)("a removed engine blocks SearXNG only if it is the saved default (%p)", async (default_provider, name) => {
  const { api, user } = open({ default_provider });
  api.route(`GET ${enginesPath}`, { body: { available: ["current"], selected: ["removed"] } });
  await screen.findByRole("searchbox");
  expect(screen.getByRole("option", { name: new RegExp(name), selected: true })).toBeTruthy();
  await user.type(screen.getByRole("searchbox"), "clip{Enter}");
  if (default_provider) {
    expect(screen.getByRole("heading", { name: "Your default provider can’t be used" })).toBeTruthy();
    expect(api.sent("POST", searchPath)).toEqual([]);
  } else {
    expect(await screen.findByText("Brave Search: “clip”")).toBeTruthy();
  }
});

test("a temporary request limit offers a retry with the same default rather than a setup action", async () => {
  const { api, user } = open();
  api.route(`POST ${searchPath}`, { status: 429 });
  await user.type(await screen.findByRole("searchbox"), "clip{Enter}");
  expect(await screen.findByRole("heading", { name: "Brave Search isn’t responding" })).toBeTruthy();
  api.route(`POST ${searchPath}`, { body: emptyPage });
  await user.click(screen.getByRole("button", { name: "Try again" }));
  await screen.findByText("Brave Search: “clip”");
  const requests = api.sent("POST", searchPath);
  expect(requests).toHaveLength(2);
  expect(nth(requests, 0).body).toEqual(nth(requests, 1).body);
  expect(api.sent("PUT", settingsPath)).toEqual([]);
});

test("a provider that refuses its key during a search is sent to setup and is not retried", async () => {
  const { api, user } = open();
  api.route(`POST ${searchPath}`, { status: 422, body: { code: "search_provider_setup_required" } });
  const input = await screen.findByRole<HTMLInputElement>("searchbox");
  await user.type(input, "clip{Enter}");
  expect(await screen.findByRole("heading", { name: "Your default provider can’t be used" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
  expect(input.value).toBe("clip");
  await user.keyboard("{Enter}");
  expect(api.sent("POST", searchPath)).toHaveLength(1);
  expect(api.sent("PUT", settingsPath)).toEqual([]);

  api.route(`POST ${searchPath}`, { body: emptyPage });
  await chooseProvider(user, "SearXNG");
  await user.click(screen.getByRole("button", { name: "Search" }));
  await screen.findByText("SearXNG: “clip”");
  expect(screen.getByRole("option", { name: "Brave Search · Setup needed" })).toHaveProperty("disabled", true);
});
