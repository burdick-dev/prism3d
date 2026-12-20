import { expect, test } from "bun:test";
import { fakeApi } from "../../../__tests__/fake-api";
import { searchDiscover } from "../api";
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
  expect(availableProviders(settings)).toEqual([builtin, hosted]);
  expect(availableProviders({ ...settings, credentials_available: false })).toEqual([builtin]);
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
