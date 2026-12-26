import { expect, type Locator, type Page } from "@playwright/test";
import type { Design } from "../../../apps/projects/web/src/designs/model";
import type { SearchResult } from "../../../apps/projects/web/src/discover/data";
import type { DiscoverSettings } from "../../../apps/projects/web/src/settings/discover/api";
import { answerDestinations, answerRead, designsApi, test } from "./fixtures";

const domain = "printables.com";
const thumbnail = "https://imgs.search.brave.com/projects-browser-preview";
const missingThumbnail = "https://imgs.search.brave.com/projects-browser-missing";
const thumbnailSvg =
  '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="32" cy="32" r="30"/></svg>';
const searxng = {
  id: "searxng",
  name: "SearXNG",
  key_url: null,
  terms_url: null,
  has_api_key: false,
  key_needs_replacement: false,
  connection_revision: "zero",
  connection_error: null,
  checked_at: null,
};
const brave = { ...searxng, id: "brave", name: "Brave Search", has_api_key: true, connection_revision: "brave-one" };
const settings: DiscoverSettings = {
  providers: [searxng, brave],
  default_provider: "searxng",
  credentials_available: true,
  communities: [{ domain, name: "Printables", custom: false }],
};

function result(title: string, id: number, preview?: string, snippet: string | null = null): SearchResult {
  return { title, url: `https://www.printables.com/model/${id}`, domain, snippet, thumbnail_url: preview };
}

async function serveSearch(page: Page, first: readonly SearchResult[], next?: readonly SearchResult[]) {
  await answerRead(page, "/api/projects/discover/settings", settings);
  await answerRead(page, "/api/projects/discover/searxng", { available: ["DuckDuckGo"], selected: ["DuckDuckGo"] });
  await page.route(thumbnail, (route) => route.fulfill({ contentType: "image/svg+xml", body: thumbnailSvg }));
  await page.route(missingThumbnail, (route) => route.fulfill({ status: 404 }));
  await page.route("**/api/projects/discover/search", (route) => {
    if (route.request().method() !== "POST") return route.fallback();
    const request: unknown = route.request().postDataJSON();
    if (typeof request !== "object" || request === null) return route.fulfill({ status: 422 });
    const pageTwo = "page" in request && request.page === 2;
    return route.fulfill({
      json: { partial: false, next_page: !pageTwo && next ? 2 : null, results: pageTwo ? next : first },
    });
  });
}

async function search(page: Page, path = "/library/discover") {
  await page.goto(path);
  await page.getByRole("searchbox", { name: "Search model sites" }).fill("workshop");
  await page.getByRole("button", { name: "Search", exact: true }).click();
  return page.getByRole("region", { name: "Search results" }).getByRole("article");
}

test("Discover keeps the original listing when its thumbnail fails and copies the original address", async ({
  page,
}) => {
  await serveSearch(page, [result("Globe", 123, thumbnail), result("Globe stand", 456, missingThumbnail)]);
  const thumbnailFailure = page.waitForResponse(missingThumbnail);
  await search(page, "/projects/");
  const globe = page.getByRole("article", { name: "Globe", exact: true });
  await expect(globe.getByAltText("")).toBeVisible();
  await expect(globe.getByAltText("")).toHaveJSProperty("naturalWidth", 64);
  await expect(globe.getByRole("link", { name: "Open on site" })).toHaveAttribute(
    "href",
    "https://www.printables.com/model/123",
  );
  await thumbnailFailure;
  const stand = page.getByRole("article", { name: "Globe stand", exact: true });
  await expect(stand.getByAltText("")).toHaveCount(0);
  await expect(stand.getByRole("link", { name: "Open on site" })).toBeVisible();
  await expect(stand.getByRole("link", { name: "Open on site" })).toHaveAttribute(
    "href",
    "https://www.printables.com/model/456",
  );
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await globe.getByRole("button", { name: "Copy source link" }).click();
  await expect(globe.getByRole("status", { name: "Copy source link status" })).toHaveAttribute("data-state", "copied");
  await expect
    .poll(() => page.evaluate(() => navigator.clipboard.readText()))
    .toBe("https://www.printables.com/model/123");

  await page.getByRole("combobox", { name: "Search with" }).selectOption("brave");
  const trigger = globe.getByRole("button", { name: "Globe", exact: true });
  await trigger.click();
  const details = page.getByRole("dialog", { name: "Model details", exact: true });
  await expect(details.getByText(/\bSearXNG\b/)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(details).toBeHidden();
  await expect(trigger).toBeFocused();
});

const firstPage = [
  result("Wall bracket", 1, thumbnail),
  result("Short hook", 2),
  result("Cable guide", 3, thumbnail),
  result("Spool stand", 4, thumbnail, "A printable stand for spools."),
];
const secondPage = [result("Clip", 5), result("Tool tray", 6, thumbnail)];

function positions(cards: Locator) {
  return cards.evaluateAll((nodes) =>
    nodes.map((node) => {
      const { x, right, top, bottom } = node.getBoundingClientRect();
      return { x, right, top: top + window.scrollY, bottom: bottom + window.scrollY };
    }),
  );
}

type Position = Awaited<ReturnType<typeof positions>>[number];

function at(all: readonly Position[], index: number) {
  const card = all[index];
  if (!card) throw new Error(`Expected card ${index + 1}`);
  return card;
}

function expectBelow(card: Position, above: Position) {
  expect(card.x, "cards share a column").toBe(above.x);
  expect(Math.abs(card.top - above.bottom - 16), "one 16px gap, allowing for fractional pixels").toBeLessThan(1);
}

test("Discover fills shorter columns first, appends in place, and reflows down to one column", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await serveSearch(page, firstPage, secondPage);
  const cards = await search(page);
  await expect(cards.first().getByAltText("")).toHaveJSProperty("naturalWidth", 64);
  const headings = cards.getByRole("heading");
  await expect(headings).toHaveText(["Wall bracket", "Short hook", "Cable guide", "Spool stand"]);
  await expect(async () => {
    const all = await positions(cards);
    const [bracket, hook, guide, stand] = [at(all, 0), at(all, 1), at(all, 2), at(all, 3)];
    expect(hook.x).toBeGreaterThan(bracket.right);
    expect(guide.x).toBeGreaterThan(hook.right);
    expect(hook.top).toBe(bracket.top);
    expect(guide.top).toBe(bracket.top);
    expectBelow(stand, hook);
    expect(stand.top).toBeLessThan(bracket.bottom);
  }).toPass({ timeout: 5000 });

  const before = await positions(cards);
  await page.getByRole("region", { name: "Search results" }).getByRole("button", { name: "Load more" }).click();
  await expect(headings).toHaveText(["Wall bracket", "Short hook", "Cable guide", "Spool stand", "Clip", "Tool tray"]);
  await expect(async () => {
    const all = await positions(cards);
    expect(all.slice(0, 4)).toEqual(before);
    expectBelow(at(all, 4), at(all, 0));
    expectBelow(at(all, 5), at(all, 2));
  }).toPass({ timeout: 5000 });

  await page.setViewportSize({ width: 960, height: 900 });
  await expect(async () => {
    const all = await positions(cards);
    expect(at(all, 1).x).toBeGreaterThan(at(all, 0).right);
    expect(at(all, 1).top).toBe(at(all, 0).top);
    expectBelow(at(all, 2), at(all, 1));
    expectBelow(at(all, 3), at(all, 0));
  }).toPass({ timeout: 5000 });

  await page.setViewportSize({ width: 390, height: 844 });
  await expect(async () => {
    const all = await positions(cards);
    for (let index = 1; index < all.length; index++) expectBelow(at(all, index), at(all, index - 1));
  }).toPass({ timeout: 5000 });
  await expect(headings).toHaveText(["Wall bracket", "Short hook", "Cable guide", "Spool stand", "Clip", "Tool tray"]);
});

test("Discover keeps a long listing and the Close control inside the dialog insets on resize", async ({ page }) => {
  const title = "SpoolStand".repeat(12);
  await serveSearch(page, [result(title, 1)]);
  const cards = await search(page);
  await cards.getByRole("button", { name: title }).click();
  const dialog = page.getByRole("dialog", { name: "Model details" });
  const close = dialog.getByRole("button", { name: "Close" });
  const listing = dialog.getByRole("heading", { name: title });
  await expect(listing).toBeVisible();
  await expect(dialog).toHaveCSS("border-radius", "14px");
  for (const [width, inset] of [
    [1066, 24],
    [430, 16],
  ] as const) {
    await page.setViewportSize({ width, height: 800 });
    const bounds = await dialog.evaluate((node) => {
      const left = node.getBoundingClientRect().left + node.clientLeft;
      return { left, right: left + node.clientWidth, overflow: node.scrollWidth - node.clientWidth };
    });
    expect(bounds.overflow).toBe(0);
    const [heading, button] = await Promise.all([listing.boundingBox(), close.boundingBox()]);
    if (!heading || !button) throw new Error("Missing listing or Close control");
    expect(heading.x - bounds.left).toBe(inset);
    expect(bounds.right - button.x - button.width).toBe(inset);
    await expect(close).toBeInViewport({ ratio: 1 });
  }
  await close.click();
  await expect(dialog).toBeHidden();
});

test("keyboard order follows Discover results and Escape restores focus to the model details trigger", async ({
  page,
}) => {
  await serveSearch(page, firstPage);
  const cards = await search(page);
  await cards.nth(2).getByRole("link", { name: "Save a link only" }).focus();
  const trigger = cards.getByRole("button", { name: "Spool stand", exact: true });
  await page.keyboard.press("Tab");
  await expect(trigger).toBeFocused();
  await page.keyboard.press("Enter");
  const details = page.getByRole("dialog", { name: "Model details" });
  await expect(details.getByRole("heading", { name: "Spool stand" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(details).toBeHidden();
  await expect(trigger).toBeFocused();
});

test("Escape returns to the Discover import trigger and cancelling the file chooser leaves review open", async ({
  page,
  context,
}) => {
  await page.setViewportSize({ width: 375, height: 700 });
  const listing = "https://www.printables.com/model/123";
  await context.route(listing, (route) => route.fulfill({ body: "Fixture listing" }));
  await serveSearch(page, [result("Globe", 123)]);
  await answerDestinations(page);
  const cards = await search(page);
  const trigger = cards.getByRole("button", { name: "Import this model" });
  const dialog = page.getByRole("dialog", { name: "Import from Printables" });

  const opened = context.waitForEvent("page");
  await trigger.press("Enter");
  const firstTab = await opened;
  await expect(firstTab).toHaveURL(listing);
  await firstTab.close();
  await expect(dialog).toBeVisible();
  expect(await dialog.evaluate((element) => element.matches(":modal"))).toBe(true);
  await expect(dialog.getByRole("link", { name: "Open Printables" })).toHaveAttribute("href", listing);
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(trigger).toBeFocused();
  await expect(page.getByRole("searchbox", { name: "Search model sites" })).toHaveValue("workshop");

  const reopened = context.waitForEvent("page");
  await page.keyboard.press("Enter");
  const secondTab = await reopened;
  await expect(secondTab).toHaveURL(listing);
  await secondTab.close();
  await expect(dialog.getByRole("button", { name: "Choose files" })).toBeEnabled();
  await dialog.getByLabel("Choose files", { exact: true }).dispatchEvent("cancel", { bubbles: true });
  await expect(dialog).toBeVisible();
  const file = page.waitForEvent("filechooser");
  await dialog.getByRole("button", { name: "Choose files" }).press("Enter");
  await (await file).setFiles({
    name: "globe.scad",
    mimeType: "text/plain",
    buffer: Buffer.from("sphere(10);\n"),
  });
  await expect(dialog.getByRole("group", { name: "globe.scad", exact: true })).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Save to Library" })).toBeEnabled();
});

test("saving a private Discover link sends only the text to My Designs and never visits the listing", async ({
  page,
}) => {
  const saved: Design = {
    id: "private-globe-link",
    status: "active",
    details: {
      title: "Globe fixture",
      source_url: "https://www.printables.com/model/123",
      notes: null,
      stage: "idea",
      priority: "normal",
      printer_type: null,
      material: null,
    },
    target: null,
  };
  let items: Design[] = [];
  await page.route(`**${designsApi}`, (route) => {
    const request = route.request();
    if (request.method() === "GET") {
      return route.fulfill({ json: { scope: "maker-scope", revision: items.length ? "saved" : "empty", items } });
    }
    if (request.method() !== "POST" || request.headers()["x-prism3d-design-scope"] !== "maker-scope") {
      return route.fallback();
    }
    const json: unknown = request.postDataJSON();
    expect(json).toEqual({ request_id: expect.any(String), details: saved.details });
    items = [saved];
    return route.fulfill({ status: 201, json: { id: saved.id } });
  });
  await serveSearch(page, [result("Globe fixture", 123, "https://www.printables.com/untrusted.png")]);
  const cards = await search(page);
  await cards.getByRole("link", { name: "Save a link only" }).click();
  await expect(page.getByLabel("Address", { exact: true })).toHaveValue("https://www.printables.com/model/123");
  await expect(page.getByLabel("Title", { exact: true })).toHaveValue("Globe fixture");
  await page.getByRole("button", { name: "Save link", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Globe fixture", level: 1 })).toBeVisible();
  await expect(page).toHaveURL("/workspace");
  // Any listing, untrusted image or Library write would fail the fixture.
});
