import { expect, type Page, test } from "@playwright/test";
import { signIn } from "./sign-in";

async function pickEngine(page: Page, engine: string, previous?: string) {
  await expect(page.getByRole("heading", { name: "Choose search engines" })).toBeVisible();
  if (previous) await expect(page.getByRole("checkbox", { name: previous, exact: true })).toBeChecked();
  await page.getByRole("checkbox", { name: engine, exact: true }).check();
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByRole("button", { name: "Change engines", exact: true })).toBeVisible();
}

test("SearXNG uses saved engine preferences without mixing results across changes", async ({ page, context }) => {
  await signIn(page);
  let selected: string[] = [];
  let revision = 0;
  const requests: { page: number; searxng_revision?: string }[] = [];
  await context.route("**/api/projects/discover/settings", (route) =>
    route.fulfill({
      json: {
        providers: [{ id: "searxng", name: "SearXNG", has_api_key: false, key_needs_replacement: false }],
        credentials_available: false,
        communities: [{ domain: "printables.com", name: "Printables", custom: false }],
      },
    }),
  );
  await context.route("**/api/projects/discover/searxng", (route) => {
    if (route.request().method() === "PUT") {
      selected = route.request().postDataJSON().engines;
      revision += 1;
      return route.fulfill({ status: 204 });
    }
    return route.fulfill({ json: { available: ["DuckDuckGo", "Mwmbl"], selected } });
  });
  await context.route("**/api/projects/discover/search", (route) => {
    const request = { page: 1, ...route.request().postDataJSON() };
    if (!selected.length) {
      return route.fulfill({ status: 409, json: { code: "searxng_engines_required" } });
    }
    requests.push(request);
    if (request.page > 1 && request.searxng_revision !== String(revision)) {
      return route.fulfill({ status: 409, json: { code: "searxng_engines_changed" } });
    }
    return route.fulfill({
      json: {
        results: [
          {
            title: selected.length === 1 ? "First cable clip" : "Replacement cable clip",
            url: `https://printables.com/model/${revision}`,
            domain: "printables.com",
            snippet: null,
          },
        ],
        next_page: revision === 1 ? 2 : null,
        partial: revision === 2,
        searxng_revision: String(revision),
        searxng_engines: selected,
        failed_engines: revision === 2 ? ["Mwmbl"] : [],
      },
    });
  });

  await page.goto("/library/discover");
  await page.getByRole("searchbox", { name: "Search model sites" }).fill("cable clip");
  const choose = page.getByRole("link", { name: "Choose search engines" });
  await expect(choose).toBeVisible();
  await expect(page.getByRole("button", { name: "Search", exact: true })).toBeDisabled();
  expect(requests).toHaveLength(0);
  await choose.click();
  await expect(page.getByRole("button", { name: "Save", exact: true })).toBeDisabled();
  await pickEngine(page, "DuckDuckGo");

  await page.goto("/library/discover");
  await page.getByRole("searchbox", { name: "Search model sites" }).fill("cable clip");
  await page.getByRole("button", { name: "Search", exact: true }).click();
  await expect(page.getByRole("article", { name: "First cable clip" })).toBeVisible();

  const settings = await context.newPage();
  await settings.goto("/settings?category=projects");
  await settings.getByRole("group", { name: "SearXNG" }).getByRole("button", { name: "Manage" }).click();
  const overview = settings.getByRole("region", { name: "Built-in search (SearXNG)" });
  await overview.getByRole("button", { name: "Learn more" }).press("Enter");
  const panel = settings.getByRole("dialog", { name: "Help" });
  await panel.getByRole("link", { name: "Open in Help" }).click();
  await expect(settings).toHaveURL("/help/projects/built-in-search");
  await settings.getByRole("link", { name: "Open Settings →" }).click();
  await expect(overview).toBeFocused();
  await settings.getByRole("button", { name: "Change engines", exact: true }).click();
  await pickEngine(settings, "Mwmbl", "DuckDuckGo");
  await page.getByRole("button", { name: "Load more" }).click();
  await expect(page.getByRole("article", { name: "First cable clip" })).toBeVisible();
  await page.getByRole("button", { name: "Search again" }).click();
  await expect(page.getByRole("article", { name: "Replacement cable clip" })).toBeVisible();
  await expect(page.getByRole("article", { name: "First cable clip" })).toBeHidden();
  await expect(page.getByText(/Did not answer: Mwmbl/)).toBeVisible();
  expect(selected).toEqual(["DuckDuckGo", "Mwmbl"]);
  expect(requests.map(({ page, searxng_revision }) => [page, searxng_revision])).toEqual([
    [1, undefined],
    [2, "1"],
    [1, undefined],
  ]);
});
