import { expect, test } from "@playwright/test";
import {
  amareloPage,
  card,
  charcoalPage,
  overview,
  polyterra,
  page as results,
  threeDFila,
} from "../../../apps/filament/web/src/catalog/__tests__/fixtures";
import type { NewSpools } from "../../../apps/filament/web/src/data/add-spools";
import { listed } from "../../../apps/filament/web/src/my-spools/__tests__/fixtures";
import { emptyPlaces, emptyStock, expectBody, fixture, json } from "./api";
import { librarySpool, stockWith } from "./stock";

const filament = "/filament/catalog/polymaker-polyterra-pla";
const color = "/filament/catalog/colors/polyterra-black";
const chosen = card("polymaker-polyterra-pla", "PolyTerra PLA");
const other = card("invented-petg", "Practice PETG", { material: "PETG" });

for (const width of [1280, 390]) {
  test(`a display-only catalog swatch stays visible and disclosed at ${width}px`, async ({ context, page }) => {
    await page.setViewportSize({ width, height: 844 });
    const copper = { ...charcoalPage.color, name: "Copper", hex: null, hexes: [], lab: null };
    const missing = { ...copper, id: "unknown-swatch", name: "No-code Green" };
    const body = { ...polyterra, filament: { ...polyterra.filament, colors: [copper, missing] } };
    await fixture(context, {
      "GET /api/filament/catalog": json(overview),
      "GET /api/filament/catalog/filaments": json(
        results([{ ...chosen, color_count: 2, swatches: ["#B87333", null] }]),
      ),
      [`GET /api/filament/catalog/filaments/${body.filament.id}`]: json({
        ...body,
        approximate_swatches: { [copper.id]: "#B87333" },
      }),
      [`GET /api${color}`]: json({ ...charcoalPage, color: copper, approximate_swatch: "#B87333" }),
      "GET /api/filament/spools": json(emptyStock),
    });
    const copperFill = "rgb(184, 115, 51)";
    await page.goto("/filament/catalog");
    const cardSwatches = page.locator(".filament-catalog-swatches .swatch");
    await expect(cardSwatches.first()).toHaveCSS("background-color", copperFill);
    await expect(cardSwatches.last()).toHaveCSS("border-top-style", "dashed");
    await page.getByRole("link", { name: "PolyTerra PLA", exact: true }).click();

    const grid = page.getByRole("region", { name: "Colors" });
    await expect(grid.getByRole("link", { name: "Copper", exact: true })).toBeVisible();
    const row = grid.locator("li").filter({ has: page.getByRole("link", { name: "Copper", exact: true }) });
    await expect(row.locator(".swatch")).toHaveCSS("background-color", copperFill);
    await row.getByRole("link", { name: "Copper" }).click();

    const status = page.getByRole("region", { name: "Color", exact: true }).locator('[data-swatch="approximate"]');
    await expect(status.locator(".filament-color-detail-name")).toBeVisible();
    await expect(status.locator(".color-block")).toHaveCSS("background-color", copperFill);
  });
}

test.describe("catalog color names on a phone in English", () => {
  test.use({ locale: "en-GB", viewport: { width: 390, height: 844 } });

  test("either spelling opens the same color, with the localized name leading", async ({ context, page }) => {
    const filamentId = threeDFila.filament.id;
    const colorId = amareloPage.color.id;
    const fila = card(filamentId, "PLA", { brand: "3D Fila", color_count: 2 });
    await fixture(context, {
      "GET /api/filament/catalog": json(overview),
      "GET /api/filament/catalog/filaments": (route, request, url) => {
        const term = url.searchParams.get("q");
        const found = term === "Amarelo" || (term === "Yellow" && url.searchParams.get("locale") === "en-GB");
        return json(results(found ? [fila] : []))(route, request, url);
      },
      [`GET /api/filament/catalog/filaments/${filamentId}`]: (route, request, url) => {
        const { localized_names: _, ...original } = threeDFila;
        return json(url.searchParams.get("locale") === "en-GB" ? threeDFila : original)(route, request, url);
      },
      [`GET /api/filament/catalog/colors/${colorId}`]: (route, request, url) => {
        const { localized_name: _, ...original } = amareloPage;
        return json(url.searchParams.get("locale") === "en-GB" ? amareloPage : original)(route, request, url);
      },
      "GET /api/filament/spools": json(emptyStock),
    });

    await page.goto("/filament/catalog");
    const search = page.getByRole("searchbox", { name: "Search the catalog" });
    await search.fill("Amarelo");
    await expect(page.getByRole("link", { name: "PLA", exact: true })).toBeVisible();
    await search.fill("unmatched color");
    await expect(page.getByRole("link", { name: "PLA", exact: true })).toHaveCount(0);
    await search.fill("Yellow");
    await expect(page).toHaveURL("/filament/catalog?q=Yellow");
    await page.getByRole("link", { name: "PLA", exact: true }).click();
    const grid = page.getByRole("region", { name: "Colors" });
    await expect(grid.getByRole("link", { name: "Jabuticaba" })).toBeVisible();
    await expect(grid.getByRole("link", { name: "Amarelo" })).toHaveCount(0);
    await grid.getByRole("link", { name: "Yellow" }).click();
    await expect(page).toHaveURL(`/filament/catalog/colors/${colorId}`);
    const heading = page.getByRole("heading", { level: 1, name: "Yellow" });
    await expect(heading).toBeFocused();
    await expect(page.getByText("Amarelo", { exact: true })).toBeVisible();
  });
});

test("Filament opens My spools and restores catalog search and material after Back", async ({ context, page }) => {
  await fixture(context, {
    "GET /api/filament/spools": json(emptyStock),
    "GET /api/filament/catalog": json(overview),
    "GET /api/filament/catalog/filaments": (route, request, url) => {
      const searched = url.searchParams.get("q") === "polyterra";
      const filtered = url.searchParams.get("material") === "PLA";
      return json(results(searched && filtered ? [chosen] : [chosen, other]))(route, request, url);
    },
  });

  await page.goto("/filament");
  await expect(page).toHaveURL("/filament/spools");
  await expect(page.getByRole("navigation", { name: "Main", exact: true })).toHaveCount(0);
  await expect(page.getByRole("link", { name: "Settings", exact: true })).toHaveCount(0);
  await page.getByRole("navigation", { name: "Filament" }).getByRole("link", { name: "Catalog" }).click();
  await expect(page).toHaveURL("/filament/catalog");
  await expect(page.getByRole("heading", { level: 1, name: "Filament" })).toBeVisible();
  await expect(page.getByRole("listitem")).toHaveCount(2);
  const credit = page.getByRole("link", { name: "https://openfilamentdatabase.org", exact: true }).first();
  await expect(credit).toHaveAttribute("href", "https://openfilamentdatabase.org");
  const search = page.getByRole("searchbox", { name: "Search the catalog" });
  await search.fill("polyterra");
  const material = page.getByRole("group", { name: "Material" }).getByRole("button", { name: "PLA", exact: true });
  await material.click();
  await expect(page).toHaveURL("/filament/catalog?q=polyterra&material=PLA");
  await expect(page.getByRole("listitem")).toHaveCount(1);
  await page.getByRole("listitem").getByRole("heading", { level: 2 }).getByRole("link").click();
  await expect(page).toHaveURL(filament);
  await expect(page.getByRole("heading", { level: 1, name: "PolyTerra PLA" })).toBeFocused();
  await expect(
    page.getByRole("region", { name: "Colors" }).getByRole("link", { name: "Charcoal Black" }),
  ).toBeVisible();

  await page.goBack();
  await expect(page).toHaveURL("/filament/catalog?q=polyterra&material=PLA");
  await expect(search).toHaveValue("polyterra");
  await expect(material).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByRole("listitem")).toHaveCount(1);
});

test("saving from a catalog color opens the spool and its code finds it in both lists", async ({ context, page }) => {
  const saved = { ...librarySpool, lot: "TEST-LOT-42" };
  const similar = listed("C4ZNQ", "Cotton White");
  let created = false;
  await fixture(context, {
    [`GET /api${color}`]: (route, request, url) =>
      json({ ...charcoalPage, owned: created ? 1 : 0 })(route, request, url),
    "GET /api/filament/places": json(emptyPlaces),
    "GET /api/filament/spools": (route, request, url) =>
      json(created ? stockWith([saved, similar]) : stockWith([similar]))(route, request, url),
    "POST /api/filament/spools": (route, request) => {
      expectBody<NewSpools>(request, {
        color_id: "polyterra-black",
        lot: "TEST-LOT-42",
        seller: "Fixture Store",
        count: 1,
      });
      expect(request.postDataJSON()).not.toHaveProperty("place");
      created = true;
      return route.fulfill({ status: 201, json: { spools: [{ code: "K7Q2M", id: "spool-K7Q2M" }] } });
    },
    "GET /api/filament/spools/K7Q2M": (route, request, url) =>
      json(created ? saved : null, created ? 200 : 404)(route, request, url),
  });

  await page.goto(color);
  await page.getByRole("link", { name: "Add a spool", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Add a spool" })).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Place" })).toHaveValue("Holding");
  await page.getByRole("textbox", { name: "Purchased from" }).fill("Fixture Store");
  await page.getByRole("textbox", { name: "Lot" }).fill("TEST-LOT-42");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page).toHaveURL("/filament/spools/K7Q2M");
  await expect(page.getByRole("heading", { level: 1, name: "Charcoal Black" })).toBeVisible();
  await expect(
    page.getByRole("region", { name: "Purchase details" }).getByText("TEST-LOT-42", { exact: true }),
  ).toBeVisible();
  await expect(page.getByRole("region", { name: "Where it is" }).getByText("Holding", { exact: true })).toBeVisible();

  await page.getByRole("link", { name: "← My spools" }).click();
  await page.getByRole("searchbox", { name: "Find a spool" }).fill("k7q2m");
  await expect(page.getByRole("listitem")).toHaveCount(1);
  await expect(page.getByRole("listitem").getByRole("link", { name: "Charcoal Black", exact: true })).toBeVisible();
  await expect(page.getByRole("listitem").getByText("Holding", { exact: true })).toBeVisible();

  await page.goto(color);
  const owned = page.getByRole("region", { name: "Your spools of this color" });
  await expect(owned.getByRole("listitem")).toHaveCount(1);
  await expect(owned.getByRole("link", { name: "Charcoal Black" })).toHaveAttribute("href", "/filament/spools/K7Q2M");
});

test("a guest can read a catalog color but must sign in at its add-spool address", async ({ context, page }) => {
  await fixture(
    context,
    {
      [`GET /api${color}`]: json(charcoalPage),
      "GET /api/filament/spools": json(emptyStock),
    },
    { role: "guest" },
  );
  await page.goto(color);
  await expect(page.getByRole("heading", { level: 1, name: "Charcoal Black" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Add a spool", exact: true })).toHaveCount(0);

  const add = "/filament/spools/new?filament=polymaker-polyterra-pla&color=polyterra-black";
  await page.goto(add);
  await expect(page.getByRole("link", { name: "Sign in", exact: true })).toHaveAttribute(
    "href",
    `/login?${new URLSearchParams({ next: add })}`,
  );
  await expect(page.getByRole("button", { name: "Save", exact: true })).toHaveCount(0);
});
