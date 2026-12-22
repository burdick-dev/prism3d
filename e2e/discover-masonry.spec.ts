import { expect, type Locator, type Page, test } from "@playwright/test";
import { required } from "./required";
import { signIn } from "./sign-in";

const preview = "https://imgs.search.brave.com/masonry-fixture";
const domain = "printables.com";
const titles = ["Wall bracket", "Short hook", "Cable guide", "Spool stand", "Clip", "Tool tray"];
const results = titles.map((title, index) => ({
  title,
  url: `https://www.${domain}/model/${index + 1}`,
  domain,
  snippet: index === 3 ? "A printable stand for spools." : null,
  thumbnail_url: index === 1 || index === 4 ? undefined : preview,
}));

async function fixtureSearch(page: Page) {
  await page.route("**/api/projects/discover/searxng", (route) =>
    route.fulfill({ json: { available: ["DuckDuckGo"], selected: ["DuckDuckGo"] } }),
  );
  await page.route("**/api/projects/library", (route) =>
    route.fulfill({ json: { storage_configured: true, projects: [] } }),
  );
  await page.route("**/api/projects/discover/settings", (route) =>
    route.fulfill({
      json: {
        providers: [{ id: "searxng", name: "SearXNG", has_api_key: false, key_needs_replacement: false }],
        credentials_available: true,
        communities: [{ domain, name: "Printables", custom: false }],
      },
    }),
  );
  await page.route("**/api/projects/discover/search", (route) => {
    const more = route.request().postDataJSON().page === 2;
    return route.fulfill({
      json: { partial: false, next_page: more ? null : 2, results: more ? results.slice(4) : results.slice(0, 4) },
    });
  });
  await page.route(preview, (route) =>
    route.fulfill({
      contentType: "image/svg+xml",
      body: '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="32" cy="32" r="30"/></svg>',
    }),
  );
}

function positions(cards: Locator) {
  return cards.evaluateAll((nodes) =>
    nodes.map((node) => {
      const { x, right, top, bottom } = node.getBoundingClientRect();
      return { x, right, top: top + window.scrollY, bottom: bottom + window.scrollY };
    }),
  );
}

type CardPosition = Awaited<ReturnType<typeof positions>>[number];

const cardAt = (all: CardPosition[], index: number) => required(all[index], `card ${index + 1}`);

function expectBelow(card: CardPosition, above: CardPosition) {
  expect(card.x, "cards share a column").toBe(above.x);
  expect(Math.abs(card.top - above.bottom - 16), "one 16px gap, allowing for fractional pixels").toBeLessThan(1);
}

test("Discover packs mixed heights, appends without moving results, and reflows to one column", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await signIn(page);
  await fixtureSearch(page);
  await page.goto("/library/discover");
  await page.getByRole("searchbox", { name: "Search model sites" }).fill("workshop");
  await page.getByRole("button", { name: "Search", exact: true }).click();

  const gallery = page.getByRole("region", { name: "Search results" });
  const cards = gallery.getByRole("article");
  const headings = cards.getByRole("heading");
  await expect.poll(() => headings.allInnerTexts()).toEqual(titles.slice(0, 4));
  await expect(cards.first().getByAltText("")).toHaveJSProperty("naturalWidth", 64);

  await expect(async () => {
    const all = await positions(cards);
    const [bracket, hook, guide, stand] = [cardAt(all, 0), cardAt(all, 1), cardAt(all, 2), cardAt(all, 3)];
    expect(hook.x).toBeGreaterThan(bracket.right);
    expect(guide.x).toBeGreaterThan(hook.right);
    expect(hook.top).toBe(bracket.top);
    expect(guide.top).toBe(bracket.top);
    expectBelow(stand, hook);
    expect(stand.top, "the second tier starts before the taller card ends").toBeLessThan(bracket.bottom);
  }).toPass({ timeout: 5000 });

  const stand = cards.getByRole("button", { name: "Spool stand", exact: true });
  await cards.nth(2).getByRole("link", { name: "Save a link only" }).focus();
  await page.keyboard.press("Tab");
  await expect(stand).toBeFocused();
  await page.keyboard.press("Enter");
  const details = page.getByRole("dialog", { name: "Model details" });
  await expect(details.getByRole("heading", { name: "Spool stand" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(details).toBeHidden();
  await expect(stand).toBeFocused();

  const firstPage = await positions(cards);
  await gallery.getByRole("button", { name: "Load more" }).click();
  await expect.poll(() => headings.allInnerTexts()).toEqual(titles);
  await expect(async () => {
    const all = await positions(cards);
    expect(all.slice(0, 4)).toEqual(firstPage);
    expectBelow(cardAt(all, 4), cardAt(all, 0));
    expectBelow(cardAt(all, 5), cardAt(all, 2));
  }).toPass({ timeout: 5000 });

  await page.setViewportSize({ width: 960, height: 900 });
  await expect(async () => {
    const all = await positions(cards);
    const [bracket, hook, guide, spool] = [cardAt(all, 0), cardAt(all, 1), cardAt(all, 2), cardAt(all, 3)];
    expect(hook.x).toBeGreaterThan(bracket.right);
    expect(hook.top).toBe(bracket.top);
    expectBelow(guide, hook);
    expectBelow(spool, bracket);
  }).toPass({ timeout: 5000 });

  await page.setViewportSize({ width: 390, height: 844 });
  await expect(async () => {
    const all = await positions(cards);
    for (let i = 1; i < all.length; i++) expectBelow(cardAt(all, i), cardAt(all, i - 1));
  }).toPass({ timeout: 5000 });
  await expect.poll(() => headings.allInnerTexts()).toEqual(titles);
});
