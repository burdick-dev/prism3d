import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import { cleanupProjectsFixture } from "../../../screen/__tests__/fixture";
import {
  click,
  first,
  mount,
  page,
  providerPicker,
  searchPath,
  second,
  settings,
  settingsPath,
  submit,
  typeQuery,
} from "./fixture";

afterEach(cleanupProjectsFixture);

test("paging and retry use the submitted scope even after the provider, query, and sites change", async () => {
  const view = mount({ [`POST ${searchPath}`]: page([first], 2) });
  await submit("stand");
  await screen.findByRole("article", { name: first.title });
  await screen.findByRole("option", { name: "SearXNG" });
  fireEvent.change(providerPicker(), { target: { value: "searxng" } });
  await typeQuery("another query");
  fireEvent.click(screen.getByText("Search in"));
  fireEvent.click(screen.getByLabelText("Model Club"));
  view.route(`POST ${searchPath}`, { status: 503 });
  click("Load more");

  expect((await screen.findByRole("alert")).dataset["error"]).toBe("more_failed");
  expect(screen.getAllByRole("article")).toEqual([screen.getByRole("article", { name: first.title })]);
  view.route(`POST ${searchPath}`, page([first, second], 3));
  click("Try again");
  await screen.findByRole("article", { name: second.title });
  const region = screen.getByRole("region", { name: "Search results" });
  expect(region.dataset["provider"]).toBe("brave");
  expect(within(region).getByRole("status", { name: "Loaded results" }).dataset["duplicates"]).toBe("true");
  expect(within(region).getAllByRole("article")).toHaveLength(2);
  const submitted = { provider: "brave", query: "stand", domains: ["makerworld.com", "models.example"] };
  expect(view.searches()).toEqual([submitted, { ...submitted, page: 2 }, { ...submitted, page: 2 }]);
});

test("a page containing only repeated listings stops further paging but keeps separate profiles", async () => {
  const duplicateTitle = { ...first, listing_profile_id: "22" };
  const otherProfile = { ...first, listing_profile_id: "33", url: "https://makerworld.com/en/models/1#profileId-33" };
  const view = mount({ [`POST ${searchPath}`]: page([duplicateTitle, otherProfile], 2) });
  await submit("spool");
  await screen.findByRole("article", { name: "Spool guide · Profile 22" });
  await screen.findByRole("article", { name: "Spool guide · Profile 33" });
  view.route(`POST ${searchPath}`, page([duplicateTitle, otherProfile], 3));
  click("Load more");
  await waitFor(() => expect(screen.queryAllByRole("button", { name: /load(ing)? more/i }).length).toBe(0));
  expect(screen.getAllByRole("article")).toHaveLength(2);
});

test("appending a page keeps an existing result and its keyboard focus", async () => {
  const view = mount({ [`POST ${searchPath}`]: page([first], 2) });
  await submit("spool");
  const opener = await screen.findByRole("button", { name: first.title });
  opener.focus();
  view.route(`POST ${searchPath}`, page([second]));
  click("Load more");
  await screen.findByRole("article", { name: second.title });
  expect(screen.getByRole("button", { name: first.title })).toBe(opener);
  expect(document.activeElement).toBe(opener);
});

test("a late continuation cannot replace the result of a newer explicit search", async () => {
  const waiting = Promise.withResolvers<ReturnType<typeof page>>();
  const started = Promise.withResolvers<void>();
  mount({
    [`POST ${searchPath}`]: ({ body }) => {
      if (typeof body !== "object" || body === null) throw new Error("Missing search scope");
      if ("page" in body && body.page === 2) {
        started.resolve();
        return waiting.promise;
      }
      return "query" in body && body.query === "new result" ? page([second]) : page([first], 2);
    },
  });
  await submit("first result");
  await screen.findByRole("article", { name: first.title });
  click("Load more");
  await started.promise;
  try {
    await submit("new result");
    await screen.findByRole("article", { name: second.title });
  } finally {
    waiting.resolve(page([{ ...first, title: "Late result" }]));
  }
  // Let the delivered response and its Lit update settle before inspecting the gallery.
  await new Promise(requestAnimationFrame);
  expect(screen.getAllByRole("article")).toEqual([screen.getByRole("article", { name: second.title })]);
});

test("partial engine results report the union of failed engines and never mix engine revisions", async () => {
  const enginePage = (results: unknown[], next_page: number, failed_engines: string[]) => ({
    body: {
      results,
      next_page,
      failed_engines,
      partial: true,
      searxng_revision: "before",
      searxng_engines: ["Engine One", "Engine Two"],
    },
  });
  const view = mount({
    [`GET ${settingsPath}`]: { body: { ...settings, default_provider: "searxng" } },
    [`POST ${searchPath}`]: enginePage([first], 2, ["Engine One"]),
  });
  await submit("clip");
  const loaded = await screen.findByRole("status", { name: "Loaded results" });
  expect(loaded.dataset["partial"]).toBe("true");
  view.route(`POST ${searchPath}`, enginePage([second], 3, ["Engine Two", "Engine One"]));
  click("Load more");
  await screen.findByRole("article", { name: second.title });
  expect(loaded.dataset["failedEngines"]).toBe("Engine One, Engine Two");

  view.route(`POST ${searchPath}`, { status: 409, body: { code: "searxng_engines_changed" } });
  click("Load more");
  expect((await screen.findByRole("alert")).dataset["error"]).toBe("searxng_engines_changed");
  expect(screen.getAllByRole("article")).toHaveLength(2);
  view.route(`POST ${searchPath}`, page([]));
  click("Search again");
  await waitFor(() => expect(screen.getByRole("region", { name: "Search results" }).dataset["state"]).toBe("empty"));
  const scope = { provider: "searxng", query: "clip", domains: ["makerworld.com", "models.example"] };
  expect(view.searches()).toEqual([
    scope,
    { ...scope, page: 2, searxng_revision: "before" },
    { ...scope, page: 3, searxng_revision: "before" },
    scope,
  ]);
});

test("if a built-in continuation loses its engines, it keeps earlier matches and offers engine review", async () => {
  const view = mount({
    [`GET ${settingsPath}`]: { body: { ...settings, default_provider: "searxng" } },
    [`POST ${searchPath}`]: { body: { results: [first], next_page: 2, partial: true } },
  });
  await submit("clip");
  const card = await screen.findByRole("article", { name: first.title });
  view.route(`POST ${searchPath}`, { status: 409, body: { code: "searxng_engines_missing" } });
  click("Load more");
  expect((await screen.findByRole("alert")).dataset["error"]).toBe("searxng_engines_missing");
  expect(screen.getByRole("link", { name: "Review search engines" }).getAttribute("href")).toBe(
    "/settings?category=projects#searxng-engines",
  );
  expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
  expect(screen.getByRole("article", { name: first.title })).toBe(card);
});

test("a scoped empty search can be edited or broadened on request", async () => {
  const view = mount({ [`POST ${searchPath}`]: page([]) });
  const input = await typeQuery("clip");
  fireEvent.click(screen.getByText("Search in"));
  fireEvent.click(screen.getByLabelText("Model Club"));
  await submit("clip");
  expect((await screen.findByRole("region", { name: "Search results" })).dataset["state"]).toBe("empty");
  click("Edit search");
  expect(document.activeElement).toBe(input);
  view.route(`POST ${searchPath}`, page([second]));
  click("Search all model sites");
  await screen.findByRole("article", { name: second.title });
  expect(view.searches()).toEqual([
    { provider: "brave", query: "clip", domains: ["makerworld.com"] },
    { provider: "brave", query: "clip", domains: ["makerworld.com", "models.example"] },
  ]);
});
