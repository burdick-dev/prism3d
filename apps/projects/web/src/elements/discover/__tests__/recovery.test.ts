import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import { cleanupProjectsFixture } from "../../../screen/__tests__/fixture";
import {
  brave,
  click,
  enginesPath,
  first,
  mount,
  page,
  searchButton,
  searchPath,
  searxng,
  settings,
  settingsPath,
  submit,
  typeQuery,
} from "./fixture";

afterEach(cleanupProjectsFixture);

test("missing search configuration links to Library settings without sending a query", async () => {
  const view = mount({
    [`GET ${settingsPath}`]: {
      body: { ...settings, default_provider: null, providers: [{ ...brave, key_refused: true }] },
    },
  });
  expect((await screen.findByRole("link", { name: "Open Library settings" })).getAttribute("href")).toBe(
    "/settings?category=projects",
  );
  expect(screen.queryByRole("searchbox")).toBeNull();
  expect(view.searches()).toEqual([]);
});

test("built-in search with no engines selected points to the engine chooser", async () => {
  const view = mount({
    [`GET ${settingsPath}`]: { body: { ...settings, default_provider: null, providers: [searxng] } },
    [`GET ${enginesPath}`]: { body: { available: ["Engine One"], selected: [] } },
  });
  expect((await screen.findByRole("alert")).dataset["error"]).toBe("searxng_engines_required");
  expect(screen.getByRole("link", { name: "Choose search engines" }).getAttribute("href")).toBe(
    "/settings?category=projects#searxng-engines",
  );
  await typeQuery("guide");
  expect(searchButton().disabled).toBe(true);
  expect(view.searches()).toEqual([]);
});

test("a retired engine without a replacement points to engine review without switching providers", async () => {
  const view = mount({
    [`GET ${settingsPath}`]: { body: { ...settings, default_provider: null, providers: [searxng] } },
    [`GET ${enginesPath}`]: { body: { available: ["Engine One"], selected: ["Retired Engine"] } },
  });
  expect((await screen.findByRole("alert")).dataset["error"]).toBe("searxng_engines_missing");
  expect(screen.getByRole("link", { name: "Review search engines" }).getAttribute("href")).toBe(
    "/settings?category=projects#searxng-engines",
  );
  expect(screen.queryByRole("button", { name: "Switch provider" })).toBeNull();
  await typeQuery("guide");
  expect(searchButton().disabled).toBe(true);
  expect(view.searches()).toEqual([]);
});

test("a failed engine catalog can be reloaded without falling back to another provider", async () => {
  const view = mount({
    [`GET ${settingsPath}`]: { body: { ...settings, default_provider: "searxng" } },
    [`GET ${enginesPath}`]: { status: 503 },
  });
  expect((await screen.findByRole("alert")).dataset["error"]).toBe("engine_list_unavailable");
  await typeQuery("guide");
  expect(searchButton().disabled).toBe(true);
  view.route(`GET ${enginesPath}`, { body: { available: ["Engine One"], selected: ["Engine One"] } });
  click("Reload engine list");
  await waitFor(() => expect(searchButton().disabled).toBe(false));
  expect(view.searches()).toEqual([]);
});

test("a temporary limit can be retried without changing the submitted query", async () => {
  const view = mount({
    [`GET ${settingsPath}`]: { body: { ...settings, providers: [brave] } },
    [`POST ${searchPath}`]: { status: 429 },
  });
  await submit("clip");
  expect((await screen.findByRole("alert")).dataset["error"]).toBe("search_unavailable");
  expect(screen.getByRole("link", { name: "Open Library settings" }).getAttribute("href")).toBe(
    "/settings?category=projects",
  );
  await typeQuery("different query");
  view.route(`POST ${searchPath}`, page([first]));
  click("Try again");
  expect(await screen.findByRole("article", { name: first.title })).toBe(screen.getByRole("article"));
  const scope = { provider: "brave", query: "clip", domains: ["makerworld.com", "models.example"] };
  expect(view.searches()).toEqual([scope, scope]);
});

test("an overlong scope asks for an edit rather than resubmitting unchanged", async () => {
  mount({ [`POST ${searchPath}`]: { status: 422, body: { code: "scope_too_long" } } });
  await submit("overlong scope");
  expect((await screen.findByRole("alert")).dataset["error"]).toBe("scope_too_long");
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
  click("Edit search");
  const input = screen.getByRole<HTMLInputElement>("searchbox");
  expect(document.activeElement).toBe(input);
  expect(input.value).toBe("overlong scope");
});

test("moving keyboard focus out of the community choices dismisses the dropdown", async () => {
  mount();
  const input = await typeQuery("guide");
  const toggle = screen.getByText("Search in");
  fireEvent.click(toggle);
  expect(toggle.closest("details")?.open).toBe(true);
  const choice = screen.getByLabelText("MakerWorld");
  choice.focus();
  input.focus();
  expect(toggle.closest("details")?.open).toBe(false);
});
