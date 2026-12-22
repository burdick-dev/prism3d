import { expect, test } from "bun:test";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { getSearxngEngines, putSearxngEngines, searchDiscover } from "../api";
import { availableProviders } from "../provider";

test("the first usable connection is built-in even if the vault is missing or a key needs replacing", () => {
  const builtin = {
    id: "searxng",
    name: "SearXNG",
    key_url: null,
    terms_url: null,
    has_api_key: false,
    key_needs_replacement: false,
    connection_revision: "0",
    connection_error: null,
    checked_at: null,
  };
  const hosted = { ...builtin, id: "brave", name: "Brave Search", has_api_key: true };
  const settings = {
    credentials_available: true,
    communities: [],
    providers: [
      builtin,
      hosted,
      { ...hosted, id: "tavily", key_needs_replacement: true },
      { ...hosted, id: "serper", has_api_key: false },
    ],
  };
  const catalog = { available: ["engine"], selected: ["engine"] };
  expect(availableProviders(settings, catalog)).toEqual([builtin, hosted]);
  expect(availableProviders({ ...settings, credentials_available: false }, catalog)).toEqual([builtin]);
  expect(availableProviders(settings, { ...catalog, selected: ["removed"] })).toEqual([hosted]);
  expect(availableProviders(settings, { ...catalog, available: null })).toEqual([builtin, hosted]);
});

test("the gallery receives only distinct trusted previews with the next page of a partial search", async () => {
  const first = "https://imgs.search.brave.com/one";
  const second = "https://imgs.search.brave.com/two";
  const item = { title: "Bin", url: "https://makerworld.com/en/models/42", domain: "makerworld.com", snippet: null };
  fakeApi({
    "POST /api/projects/discover/search": {
      body: {
        results: [
          {
            ...item,
            thumbnail_url: "https://untrusted.example/image",
            images: [first, "http://imgs.search.brave.com/no", first, second],
          },
          { ...item, url: "javascript:alert(1)" },
        ],
        partial: true,
        next_page: 3,
      },
    },
  });
  expect(await searchDiscover({ query: "bin", domains: ["makerworld.com"], provider: "searxng", page: 2 })).toEqual({
    kind: "results",
    results: [{ ...item, thumbnail_url: first, images: [first, second] }],
    partial: true,
    next_page: 3,
  });
});

const searchPath = "/api/projects/discover/search";
const enginesPath = "/api/projects/discover/searxng";
const scope = { provider: "searxng", query: "bin", domains: ["makerworld.com"], page: 2 };
const page = { results: [], partial: false, next_page: null };

test("a SearXNG search forwards its first page revision; hosted search never sends or adopts it", async () => {
  const api = fakeApi({ [`POST ${searchPath}`]: { body: { ...page, searxng_revision: "opaque" } } });
  expect(await searchDiscover(scope, "opaque")).toEqual({ kind: "results", ...page, searxng_revision: "opaque" });
  expect(nth(api.sent("POST", searchPath), 0).body).toEqual({ ...scope, searxng_revision: "opaque" });
  const hosted = { ...scope, provider: "brave" };
  expect(await searchDiscover(hosted, "opaque")).toEqual({ kind: "results", ...page });
  expect(nth(api.sent("POST", searchPath), 1).body).toEqual(hosted);
});

test.each(["searxng_engines_required", "searxng_engines_changed"])(
  "SearXNG exposes the typed %s conflict",
  async (code) => {
    fakeApi({ [`POST ${searchPath}`]: { status: 409, body: { code } } });
    expect(await searchDiscover(scope)).toEqual({ kind: code });
    await expect(searchDiscover({ ...scope, provider: "brave" })).rejects.toThrow(/409/);
  },
);

test("an untyped SearXNG conflict stays a generic search failure", async () => {
  fakeApi({ [`POST ${searchPath}`]: { status: 409 } });
  await expect(searchDiscover(scope)).rejects.toThrow(/409/);
});

test("SearXNG settings distinguish an absent installation from an unsafe catalog with saved engines", async () => {
  const api = fakeApi({ [`GET ${enginesPath}`]: { status: 404 } });
  const { signal } = new AbortController();
  expect(await getSearxngEngines(signal)).toBeNull();
  const snapshot = { available: null, selected: ["example"] };
  api.route(`GET ${enginesPath}`, { body: snapshot });
  expect(await getSearxngEngines(signal)).toEqual(snapshot);
});

test("SearXNG can clear the profile with an empty list and rejects a failed write", async () => {
  const api = fakeApi({ [`PUT ${enginesPath}`]: { status: 204 } });
  await putSearxngEngines([]);
  expect(nth(api.sent("PUT", enginesPath), 0).body).toEqual({ engines: [] });
  api.route(`PUT ${enginesPath}`, { status: 422 });
  await expect(putSearxngEngines(["example"])).rejects.toThrow(/422/);
});
