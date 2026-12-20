import { expect, type Page, test } from "@playwright/test";
import { signIn } from "./sign-in";

const providers = [
  { id: "searxng", name: "SearXNG", has_api_key: false },
  { id: "brave", name: "Brave Search", has_api_key: true },
].map((provider) => ({
  ...provider,
  key_url: null,
  terms_url: null,
  key_needs_replacement: false,
  connection_revision: "1",
  connection_error: null,
  checked_at: null,
}));

async function fixture(page: Page) {
  let saved: string | null = null;
  let refused = false;
  const saves: unknown[] = [];
  const searches: unknown[] = [];
  await page.route("**/api/projects/discover/settings", (route) => {
    if (route.request().method() === "PUT") {
      const update = route.request().postDataJSON();
      saves.push(update);
      saved = update.default_provider;
      return route.fulfill({ status: 204 });
    }
    return route.fulfill({
      json: {
        default_provider: saved,
        providers: providers.map((provider) => ({ ...provider, key_refused: refused && provider.id === "brave" })),
        credentials_available: true,
        communities: [{ domain: "printables.com", name: "Printables", custom: false }],
      },
    });
  });
  await page.route("**/api/projects/discover/searxng", (route) =>
    route.fulfill({ json: { available: ["DuckDuckGo"], selected: ["DuckDuckGo"] } }),
  );
  await page.route("**/api/projects/discover/search", (route) => {
    searches.push(route.request().postDataJSON());
    return route.fulfill({ json: { results: [], partial: false, next_page: null } });
  });
  return {
    saves,
    searches,
    refuse: () => {
      refused = true;
    },
  };
}

test("save a default from Settings, switch for one visit, and clear an unavailable default", async ({ page }) => {
  await signIn(page);
  const { saves, searches, refuse } = await fixture(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/settings?category=projects#discover-default-provider");
  await expect(page.getByRole("heading", { name: "Choose a default search provider" })).toBeVisible();
  await page.getByRole("radio", { name: "Brave Search", exact: true }).check();
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByText(/Your next Discover visit opens with Brave Search/)).toBeVisible();
  expect(searches).toHaveLength(0);

  await page.goto("/library/discover");
  await page.getByRole("button", { name: "Search with: Brave Search, your default" }).click();
  await page.getByRole("radio", { name: /SearXNG/ }).check();
  await page.getByRole("button", { name: "Done" }).click();
  expect(searches).toHaveLength(0);
  expect(saves).toHaveLength(1);
  await page.reload();
  await expect(page.getByRole("button", { name: "Search with: Brave Search, your default" })).toBeVisible();

  refuse();
  await page.reload();
  await expect(page.getByRole("heading", { name: "Your default provider can’t be used" })).toBeVisible();
  await page.getByRole("searchbox").fill("spool holder");
  await expect(page.getByRole("button", { name: "Search", exact: true })).toBeDisabled();
  expect(searches).toHaveLength(0);
  await page.getByRole("link", { name: "Open search settings" }).click();
  await page.getByRole("button", { name: "Clear default" }).click();
  await expect(page.getByRole("button", { name: "Choose default" })).toBeVisible();
  await page.goto("/library/discover");
  await expect(page.getByRole("button", { name: "Search with: SearXNG" })).toBeVisible();
  expect(saves).toEqual([
    { action: "set_default_provider", default_provider: "brave" },
    { action: "set_default_provider", default_provider: null },
  ]);
  expect(searches).toHaveLength(0);
});
