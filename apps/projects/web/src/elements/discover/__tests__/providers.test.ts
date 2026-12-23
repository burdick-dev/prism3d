import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import { cleanupProjectsFixture } from "../../../screen/__tests__/fixture";
import {
  brave,
  click,
  enginesPath,
  mount,
  providerPicker,
  searchButton,
  searchPath,
  searxng,
  settings,
  settingsPath,
  submit,
  typeQuery,
} from "./fixture";

afterEach(cleanupProjectsFixture);

test("a hosted default searches without waiting for the built-in catalog", async () => {
  const configured = { body: { available: ["Engine One"], selected: ["Engine One"] } };
  const catalog = Promise.withResolvers<typeof configured>();
  const view = mount({ [`GET ${enginesPath}`]: () => catalog.promise });
  await screen.findByRole("searchbox");
  expect(providerPicker().value).toBe("brave");
  expect(screen.getByRole("option", { name: /SearXNG/ })).toHaveProperty("disabled", true);
  expect(view.searches()).toEqual([]);
  try {
    await submit(" a guide ");
    expect((await screen.findByRole("region", { name: "Search results" })).dataset["provider"]).toBe("brave");
    expect(view.searches()).toEqual([
      { provider: "brave", query: "a guide", domains: ["makerworld.com", "models.example"] },
    ]);
  } finally {
    catalog.resolve(configured);
  }
  await waitFor(() => expect(screen.getByRole("option", { name: "SearXNG" })).toHaveProperty("disabled", false));
});

test("provider staging and the communities dropdown do not spend credits or clear the draft", async () => {
  const view = mount();
  const input = await typeQuery("clip");
  const group = screen.getByText("Search in");
  fireEvent.click(group);
  const site = screen.getByLabelText<HTMLInputElement>("Model Club");
  fireEvent.click(site);
  await waitFor(() => expect(site.checked).toBe(false));
  fireEvent.keyDown(site, { key: "Escape" });
  expect(document.activeElement).toBe(group);
  await screen.findByRole("option", { name: "SearXNG" });
  fireEvent.change(providerPicker(), { target: { value: "searxng" } });
  await view.tagged.updateComplete;
  expect(input.value).toBe("clip");
  expect(site.checked).toBe(false);
  expect(view.searches()).toEqual([]);
  await submit("clip");
  await screen.findByRole("region", { name: "Search results" });
  expect(view.searches()).toEqual([{ provider: "searxng", query: "clip", domains: ["makerworld.com"] }]);
});

test("selecting no communities prevents submission", async () => {
  const view = mount();
  await typeQuery("clip");
  fireEvent.click(screen.getByText("Search in"));
  fireEvent.click(screen.getByLabelText("MakerWorld"));
  fireEvent.click(screen.getByLabelText("Model Club"));
  await view.tagged.updateComplete;
  expect(searchButton().disabled).toBe(true);
  fireEvent.submit(screen.getByRole("form", { name: "Discover search" }));
  expect(view.searches()).toEqual([]);
});

test.each([
  { providers: [searxng] },
  { providers: [searxng, { ...brave, has_api_key: false }] },
  { providers: [searxng, { ...brave, key_refused: true }] },
])("an unavailable saved default stays selected until the visitor explicitly switches", async ({ providers }) => {
  const view = mount({ [`GET ${settingsPath}`]: { body: { ...settings, providers } } });
  await waitFor(() => expect(screen.getByRole("alert").dataset["error"]).toBe("search_provider_setup_required"));
  expect(providerPicker().value).toBe("brave");
  const input = await typeQuery("clip");
  expect(searchButton().disabled).toBe(true);
  await screen.findByRole("button", { name: "Switch provider" });
  click("Switch provider");
  expect(document.activeElement).toBe(providerPicker());
  fireEvent.change(providerPicker(), { target: { value: "searxng" } });
  await view.tagged.updateComplete;
  expect(searchButton().disabled).toBe(false);
  expect(input.value).toBe("clip");
  expect(view.searches()).toEqual([]);
});

test("a provider that refuses its key asks for setup instead of repeated searches", async () => {
  const view = mount({
    [`POST ${searchPath}`]: { body: { code: "search_provider_setup_required" }, status: 422 },
  });
  await submit("clip");
  const alert = await screen.findByRole("alert");
  expect(alert.dataset["error"]).toBe("search_provider_setup_required");
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
  expect(searchButton().disabled).toBe(true);
  expect(view.searches()).toHaveLength(1);
});
