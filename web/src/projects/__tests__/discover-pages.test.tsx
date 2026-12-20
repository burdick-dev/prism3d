import { expect, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi, type Sent } from "../../__tests__/fake-api";
import { ProjectsApp } from "../app";
import type { SearchScope } from "../data/api";
import { brave, emptyPage, searchPath, settings, settingsPath, tavily } from "./fixtures";

const models = Array.from({ length: 12 }, (_, index) => ({
  title: `Cable clip ${index + 1}`,
  url: `https://printables.com/model/${index + 1}`,
  domain: "printables.com",
  snippet: null,
}));
const firstPage = { results: models, partial: true, next_page: 2 };
const post = `POST ${searchPath}`;

function clipSearch(provider: string, domains: string[], page: number, reply: { body?: unknown; status?: number }) {
  const expected = { provider, query: "clip", domains, page };
  return ({ body }: Sent) => {
    const scope = { page: 1, ...(body as SearchScope) };
    return Bun.deepEquals(scope, expected) ? reply : { status: 422 };
  };
}

async function open(credentials_available = true) {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: { ...settings, credentials_available } },
    [post]: { body: firstPage },
  });
  window.history.replaceState(null, "", "/projects/");
  const user = userEvent.setup();
  render(<ProjectsApp />);
  const input = await screen.findByRole<HTMLInputElement>("searchbox");
  const provider = screen.getByRole<HTMLSelectElement>("combobox", { name: "Search with" });
  return { user, api, input, provider };
}

test("bundled search needs no vault and does not offer unavailable hosted connections", async () => {
  const { user, input, provider } = await open(false);
  expect(
    within(provider)
      .getAllByRole("option")
      .map((option) => option.textContent),
  ).toEqual(["SearXNG"]);
  expect(screen.getByText(/upstream search engines/i)).toBeTruthy();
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
  expect(screen.getByRole("combobox")).toHaveProperty("value", "tavily");
  expect(screen.queryByRole("option", { name: "Brave Search" })).toBeNull();
  await user.type(input, "clip{Enter}");
  expect(await screen.findByText("Tavily: “clip”")).toBeTruthy();
});

test("staging a provider keeps results and selected sites until the next explicit search", async () => {
  const { user, api, input, provider } = await open();
  await user.click(screen.getByRole("button", { name: "Model Club" }));
  await user.type(input, "clip{Enter}");
  await screen.findByRole("article", { name: "Cable clip 12" });
  expect(screen.queryByRole("option", { name: "Tavily" })).toBeNull();
  const hinge = { ...models[0], title: "Hinge clip" };
  api.route(post, clipSearch("brave", ["printables.com"], 1, { body: { ...emptyPage, results: [hinge] } }));
  await user.selectOptions(provider, "brave");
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
  const { user, api, input, provider } = await open();
  const domains = ["printables.com", "models.example"];
  api.route(post, clipSearch("searxng", domains, 1, { body: firstPage }));
  await user.type(input, "clip{Enter}");
  expect(await screen.findByText(/results may be incomplete/i)).toBeTruthy();
  await user.type(input, " large");
  await user.click(screen.getByRole("button", { name: "Model Club" }));
  api.route(post, clipSearch("searxng", domains, 2, { status: 503 }));
  await user.click(screen.getByRole("button", { name: "Load more" }));
  expect((await screen.findByRole("alert")).textContent).toMatch(/could not load more/i);
  expect(screen.getAllByRole("article")).toHaveLength(12);
  await user.click(screen.getByRole("button", { name: "Switch provider" }));
  expect(document.activeElement === provider).toBe(true);
  await user.selectOptions(provider, "brave");
  const next = { ...models[0], title: "Snap clip", url: "https://printables.com/model/25" };
  const page = { results: [models[11], next, next], next_page: 3, partial: false };
  api.route(post, clipSearch("searxng", domains, 2, { body: page }));
  await user.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByRole("article", { name: "Snap clip" })).toBeTruthy();
  expect(screen.getByText(/13 results loaded/).textContent).toMatch(/incomplete/);
  expect(screen.getByText(/Duplicates removed/)).toBeTruthy();
  api.route(post, clipSearch("searxng", domains, 3, { body: { ...page, next_page: 4 } }));
  await user.click(screen.getByRole("button", { name: "Load more" }));
  expect(await screen.findByText(/End of results/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
  expect(screen.getAllByRole("article")).toHaveLength(13);
});

test.each(["searxng", "brave"])(
  "%s can offer another page after filtering every hit, but not a non-advancing page",
  async (id) => {
    const { user, api, input, provider } = await open();
    const domains = ["printables.com", "models.example"];
    await user.selectOptions(provider, id);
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
