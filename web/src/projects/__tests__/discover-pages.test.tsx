import { expect, test } from "bun:test";
import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi, type Sent } from "../../__tests__/fake-api";
import { ProjectsApp } from "../app";
import type { SearchScope } from "../data/api";
import {
  brave,
  configuredEngines,
  emptyPage,
  enginesPath,
  searchPath,
  settings,
  settingsPath,
  tavily,
} from "./fixtures";
import { chooseProvider, providerPicker } from "./provider-picker";

const models = Array.from({ length: 12 }, (_, index) => ({
  title: `Cable clip ${index + 1}`,
  url: `https://printables.com/model/${index + 1}`,
  domain: "printables.com",
  snippet: null,
}));
const firstPage = { results: models, partial: true, next_page: 2 };
const post = `POST ${searchPath}`;

function clipSearch(
  provider: string,
  domains: string[],
  page: number,
  reply: { body?: unknown; status?: number },
  revision?: string,
) {
  const expected = { provider, query: "clip", domains, page, ...(revision ? { searxng_revision: revision } : {}) };
  return ({ body }: Sent) => {
    const scope = { page: 1, ...(body as SearchScope) };
    return Bun.deepEquals(scope, expected) ? reply : { status: 422 };
  };
}

async function open(credentials_available = true) {
  const api = fakeApi({
    ...configuredEngines,
    [`GET ${settingsPath}`]: { body: { ...settings, credentials_available } },
    [post]: { body: firstPage },
  });
  window.history.replaceState(null, "", "/projects/");
  const user = userEvent.setup();
  render(<ProjectsApp />);
  const input = await screen.findByRole<HTMLInputElement>("searchbox");
  return { user, api, input };
}

test("bundled search needs no vault and does not offer unavailable hosted connections", async () => {
  const { user, input } = await open(false);
  await user.click(providerPicker());
  expect(screen.getAllByRole("radio").map((radio) => radio.parentElement?.textContent)).toEqual([
    "SearXNG · Built in · No key",
  ]);
  await user.keyboard("{Escape}");
  expect(document.activeElement).toBe(providerPicker());
  expect(screen.getByText(/your query is sent to Engine one/i)).toBeTruthy();
  await user.type(input, "clip{Enter}");
  expect(await screen.findByText(/12 results loaded/)).toBeTruthy();
  expect(screen.getByRole("article", { name: "Cable clip 12" })).toBeTruthy();
});

test("without built-in search the first usable key is selected, not the first hosted option", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: {
      body: {
        ...settings,
        providers: [
          { ...brave, has_api_key: false },
          { ...tavily, has_api_key: true },
        ],
      },
    },
    [post]: clipSearch("tavily", ["printables.com", "models.example"], 1, { body: emptyPage }),
  });
  window.history.replaceState(null, "", "/projects/");
  const user = userEvent.setup();
  render(<ProjectsApp />);
  const input = await screen.findByRole<HTMLInputElement>("searchbox");
  expect(providerPicker().textContent).toContain("Tavily");
  await user.click(providerPicker());
  expect(screen.queryByRole("radio", { name: /Brave Search/ })).toBeNull();
  await user.type(input, "clip{Enter}");
  expect(await screen.findByText("Tavily: “clip”")).toBeTruthy();
});

test("staging a provider keeps results and selected sites until the next explicit search", async () => {
  const { user, api, input } = await open();
  await user.click(screen.getByRole("button", { name: "Model Club" }));
  await user.type(input, "clip{Enter}");
  await screen.findByRole("article", { name: "Cable clip 12" });
  const hinge = { ...models[0], title: "Hinge clip" };
  api.route(post, clipSearch("brave", ["printables.com"], 1, { body: { ...emptyPage, results: [hinge] } }));
  await chooseProvider(user, "Brave Search");
  expect(screen.getByRole("heading", { name: "Results from SearXNG for “clip”" })).toBeTruthy();
  expect(screen.getByText(/Press Search to ask Brave Search/)).toBeTruthy();
  expect(input.value).toBe("clip");
  expect(screen.getByRole("article", { name: "Cable clip 12" })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Search" }));
  expect(await screen.findByRole("heading", { name: "Results from Brave Search for “clip”" })).toBeTruthy();
  expect(screen.getByRole("article", { name: "Hinge clip" })).toBeTruthy();
  expect(screen.getAllByRole("article")).toHaveLength(1);
  expect(screen.getByText(/1 result loaded/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
});

test("further pages use the submitted scope, keep matches on failure and stop on a repeated page", async () => {
  const { user, api, input } = await open();
  const domains = ["printables.com", "models.example"];
  const searxng_revision = "first-page-engines";
  api.route(post, clipSearch("searxng", domains, 1, { body: { ...firstPage, searxng_revision } }));
  await user.type(input, "clip{Enter}");
  expect(await screen.findByText(/results may be incomplete/i)).toBeTruthy();
  await user.type(input, " large");
  await user.click(screen.getByRole("button", { name: "Model Club" }));
  api.route(post, clipSearch("searxng", domains, 2, { status: 503 }, searxng_revision));
  await user.click(screen.getByRole("button", { name: "Load more" }));
  expect((await screen.findByRole("alert")).textContent).toMatch(/could not load more/i);
  expect(screen.getAllByRole("article")).toHaveLength(12);
  await user.click(screen.getByRole("button", { name: "Switch provider" }));
  expect(document.activeElement).toBe(screen.getByRole("radio", { name: /SearXNG/ }));
  await chooseProvider(user, "Brave Search");
  const next = { ...models[0], title: "Snap clip", url: "https://printables.com/model/25" };
  const page = { results: [models[11], next, next], next_page: 3, partial: false, searxng_revision };
  api.route(post, clipSearch("searxng", domains, 2, { body: page }, searxng_revision));
  await user.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByRole("article", { name: "Snap clip" })).toBeTruthy();
  expect(screen.getByText(/13 results loaded/).textContent).toMatch(/incomplete/);
  expect(screen.getByText(/Duplicates removed/)).toBeTruthy();
  api.route(post, clipSearch("searxng", domains, 3, { body: { ...page, next_page: 4 } }, searxng_revision));
  await user.click(screen.getByRole("button", { name: "Load more" }));
  expect(await screen.findByText(/End of results/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
  expect(screen.getAllByRole("article")).toHaveLength(13);
});

test.each(["searxng", "brave"])(
  "%s can offer another page after filtering every hit, but not a non-advancing page",
  async (id) => {
    const { user, api, input } = await open();
    const domains = ["printables.com", "models.example"];
    await chooseProvider(user, id === "searxng" ? "SearXNG" : "Brave Search");
    api.route(post, clipSearch(id, domains, 1, { body: { ...emptyPage, next_page: 2 } }));
    await user.type(input, "clip{Enter}");
    expect(await screen.findByText(/0 results loaded/)).toBeTruthy();
    api.route(post, clipSearch(id, domains, 2, { body: { results: [models[0]], partial: false, next_page: 2 } }));
    await user.click(screen.getByRole("button", { name: "Load more" }));
    expect(await screen.findByRole("article", { name: "Cable clip 1" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
  },
);

test("a delayed continuation cannot append to the replacement search", async () => {
  const { user, api, input } = await open();
  await user.type(input, "clip{Enter}");
  const later = Promise.withResolvers<{ body: typeof firstPage }>();
  api.route(post, () => later.promise);
  await user.click(await screen.findByRole("button", { name: "Load more" }));
  expect(screen.getAllByRole("article")).toHaveLength(12);
  api.route(post, { body: { ...emptyPage, results: [{ ...models[0], title: "Hinge" }] } });
  await user.clear(input);
  await user.type(input, "hinge{Enter}");
  await screen.findByRole("article", { name: "Hinge" });
  await act(async () => later.resolve({ body: firstPage }));
  expect(screen.getAllByRole("article")).toHaveLength(1);
  expect(screen.getByRole("heading", { name: "Results from SearXNG for “hinge”" })).toBeTruthy();
});

test.each([
  ["searxng_engines_required", "Choose search engines to start", "Choose search engines"],
  ["searxng_engines_missing", "Review your search engines", "Review search engines"],
])("typed %s directs the person to SearXNG settings", async (code, title, link) => {
  const { user, api, input } = await open();
  api.route(post, { status: 409, body: { code } });
  await user.type(input, "clip{Enter}");
  expect(await screen.findByRole("heading", { name: title })).toBeTruthy();
  expect(screen.getByRole("link", { name: link }).getAttribute("href")).toBe(
    "/settings?category=projects#searxng-engines",
  );
  await user.click(screen.getByRole("button", { name: "Switch provider" }));
  expect(document.activeElement).toBe(screen.getByRole("radio", { name: /SearXNG/ }));
  expect(providerPicker().textContent).toContain("SearXNG");
  expect(input.value).toBe("clip");
});

test("the saved engine selection is visible in Discover and setup never sends a search", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: { ...settings, providers: [settings.providers[0]] } },
    [`GET ${enginesPath}`]: { body: { available: ["Engine one"], selected: [] } },
  });
  window.history.replaceState(null, "", "/projects/");
  const user = userEvent.setup();
  render(<ProjectsApp />);
  expect(await screen.findByRole("heading", { name: "Choose search engines to start" })).toBeTruthy();
  expect(screen.getByText(/no search engines chosen yet/i)).toBeTruthy();
  await user.type(screen.getByRole("searchbox"), "clip{Enter}");
  expect(api.sent("POST", searchPath)).toEqual([]);
  expect(screen.getByRole("button", { name: "Search" })).toHaveProperty("disabled", true);
});

test.each([
  { status: 409, body: { code: "searxng_engines_changed" } },
  { body: { ...emptyPage, results: [{ ...models[0], title: "Wrong revision" }], searxng_revision: "changed" } },
  { body: { ...emptyPage, results: [{ ...models[0], title: "Missing revision" }] } },
])(
  "a revision conflict keeps the results and restarts the submitted search, not the current draft",
  async (conflict) => {
    const { user, api, input } = await open();
    const domains = ["printables.com", "models.example"];
    const searxng_revision = "first";
    const page = { ...firstPage, searxng_revision, searxng_engines: ["Engine one", "Engine two"] };
    api.route(post, clipSearch("searxng", domains, 1, { body: page }));
    await user.type(input, "clip{Enter}");
    await screen.findByRole("article", { name: "Cable clip 12" });
    await user.type(input, " modified");
    await chooseProvider(user, "Brave Search");
    await user.click(screen.getByRole("button", { name: "Model Club" }));
    api.route(post, clipSearch("searxng", domains, 2, conflict, searxng_revision));
    await user.click(screen.getByRole("button", { name: "Load more" }));
    const notice = await screen.findByRole("alert");
    expect(notice.textContent).toContain("Your search engines changed.");
    expect(notice.textContent).toContain("Engine one, Engine two");
    expect(screen.getByRole("article", { name: "Cable clip 12" })).toBeTruthy();
    expect(screen.getAllByRole("article")).toHaveLength(12);
    expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
    const fresh = { ...emptyPage, results: [{ ...models[0], title: "Fresh result" }], searxng_revision: "new" };
    api.route(post, clipSearch("searxng", domains, 1, { body: fresh }));
    await user.click(screen.getByRole("button", { name: "Search again" }));
    expect(await screen.findByRole("article", { name: "Fresh result" })).toBeTruthy();
    expect(screen.getAllByRole("article")).toHaveLength(1);
    expect(input.value).toBe("clip modified");
    expect(providerPicker().textContent).toContain("Brave Search");
  },
);

test("failed engine names from each page are shown once and do not change the saved engine list", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    [`GET ${enginesPath}`]: {
      body: { available: ["Engine one", "Engine two"], selected: ["Engine one", "Engine two"] },
    },
    [post]: { body: { ...firstPage, searxng_revision: "same", failed_engines: ["Engine two"] } },
  });
  window.history.replaceState(null, "", "/projects/");
  const user = userEvent.setup();
  render(<ProjectsApp />);
  expect(await screen.findByText(/Your query is sent to Engine one, Engine two/)).toBeTruthy();
  await user.type(screen.getByRole("searchbox"), "clip{Enter}");
  expect(await screen.findByText(/Did not answer: Engine two\./)).toBeTruthy();
  const extra = { ...models[0], title: "Extra clip", url: "https://printables.com/model/extra" };
  api.route(post, {
    body: {
      ...emptyPage,
      results: [extra],
      partial: true,
      searxng_revision: "same",
      failed_engines: ["Engine two", "Engine one"],
    },
  });
  await user.click(screen.getByRole("button", { name: "Load more" }));
  expect(await screen.findByText(/Did not answer: Engine two, Engine one\./)).toBeTruthy();
  expect(screen.getByText(/Your query is sent to Engine one, Engine two/)).toBeTruthy();
  expect(api.sent("PUT", enginesPath)).toEqual([]);
});
