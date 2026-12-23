import { expect, test } from "@playwright/test";
import { card, charcoalPage, overview, page as results } from "../../../web/src/filament/__tests__/fixtures";
import { listed } from "../../../web/src/filament/__tests__/spool-fixtures";
import { emptyStock, expectBody, fixture, json } from "./api";
import { librarySpool, stockWith } from "./stock";

const filament = "/filament/catalog/polymaker-polyterra-pla";
const color = "/filament/catalog/colors/polyterra-black";
const chosen = card("polymaker-polyterra-pla", "PolyTerra PLA");
const other = card("invented-petg", "Practice PETG", { material: "PETG" });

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
  await expect(page.getByRole("listitem")).toHaveCount(2);
  const search = page.getByRole("searchbox", { name: "Search the catalog" });
  await search.fill("polyterra");
  const material = page.getByRole("group", { name: "Material" }).getByRole("button", { name: "PLA", exact: true });
  await material.click();
  await expect(page).toHaveURL("/filament/catalog?q=polyterra&material=PLA");
  await expect(page.getByRole("listitem")).toHaveCount(1);
  await page.getByRole("listitem").getByRole("heading", { level: 2 }).getByRole("link").click();
  await expect(page).toHaveURL(filament);
  await expect(
    page.getByRole("region", { name: "Colors" }).getByRole("link", { name: "Charcoal Black" }),
  ).toBeVisible();

  await page.goBack();
  await expect(page).toHaveURL("/filament/catalog?q=polyterra&material=PLA");
  await expect(search).toHaveValue("polyterra");
  await expect(material).toHaveAttribute("aria-pressed", "true");
});

test("saving from a catalog color opens the spool and its code finds it in both lists", async ({ context, page }) => {
  const saved = { ...librarySpool, lot: "TEST-LOT-42" };
  const similar = listed("C4ZNQ", "Cotton White");
  let created = false;
  await fixture(context, {
    [`GET /api${color}`]: (route, request, url) =>
      json({ ...charcoalPage, owned: created ? 1 : 0 })(route, request, url),
    "GET /api/filament/places": json({ places: [], not_placed: [] }),
    "GET /api/filament/spools": (route, request, url) =>
      json(created ? stockWith([saved, similar]) : stockWith([similar]))(route, request, url),
    "POST /api/filament/spools": (route, request) => {
      expectBody(request, { color_id: "polyterra-black", lot: "TEST-LOT-42", seller: "Fixture Store" });
      created = true;
      return route.fulfill({ status: 201, json: { spools: [{ code: "K7Q2M", id: "spool-K7Q2M" }] } });
    },
    "GET /api/filament/spools/K7Q2M": (route, request, url) =>
      json(created ? saved : null, created ? 200 : 404)(route, request, url),
  });

  await page.goto(color);
  await page.getByRole("link", { name: "Add a spool", exact: true }).click();
  await expect(page.getByRole("textbox", { name: "Place" })).toHaveValue("Holding");
  await page.getByRole("textbox", { name: "Purchased from" }).fill("Fixture Store");
  await page.getByRole("textbox", { name: "Lot" }).fill("TEST-LOT-42");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page).toHaveURL("/filament/spools/K7Q2M");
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
  await expect(owned.getByRole("link", { name: "Charcoal Black" })).toHaveAttribute("href", "/filament/spools/K7Q2M");
});
