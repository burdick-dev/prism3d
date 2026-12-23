import { expect, test } from "@playwright/test";
import { jade, ocean } from "../../../web/src/filament/__tests__/on-order-fixtures";
import { chip } from "../../../web/src/filament/__tests__/place-fixtures";
import { emptyStock, expectBody, fixture, json } from "./api";

test("receiving one ordered spool into Holding leaves the other on order", async ({ context, page }) => {
  let received = false;
  await fixture(context, {
    "GET /api/filament/spools": json({ ...emptyStock, counts: { ...emptyStock.counts, on_order: 2 } }),
    "GET /api/filament/spools/on-order": (route) =>
      route.fulfill({ json: { spools: received ? [ocean] : [jade, ocean] } }),
    "GET /api/filament/places": (route) =>
      route.fulfill({ json: { places: [], not_placed: received ? [chip("J4DWT", "Jade White")] : [] } }),
    "POST /api/filament/spools/receive": (route, request) => {
      expectBody(request, { spools: ["J4DWT"], to: { place: null } });
      received = true;
      return route.fulfill({ json: { received: ["J4DWT"] } });
    },
    "GET /api/filament/catalog": json({
      version: null,
      attribution: null,
      filament_count: 0,
      brand_count: 0,
      materials: [],
      brands: [],
      colors: [],
    }),
    "GET /api/filament/catalog/filaments": json({ attribution: null, total: 0, offset: 0, filaments: [] }),
  });
  const orders = "/filament/spools?ordered=true&q=BL-10482";
  await page.goto(orders);
  const list = page.getByRole("region", { name: "On order" });
  await expect(list.getByRole("listitem")).toHaveCount(2);
  await list.getByRole("link", { name: "Receive J4DWT" }).click();
  await expect(page).toHaveURL("/filament/receive?spools=J4DWT");
  await expect(page.getByRole("radio", { name: "Holding" })).toBeChecked();
  await page.getByRole("button", { name: "Continue" }).click();
  await page.getByRole("button", { name: "Without labels" }).click();
  await expect(
    page.getByRole("region", { name: "J4DWT is now in stock" }).getByText("Holding", { exact: true }),
  ).toBeVisible();

  await page.goto("/filament/places");
  await expect(page.getByRole("region", { name: "Holding" }).getByRole("link", { name: "· J4DWT" })).toBeVisible();
  await page.goto(orders);
  await expect(list.getByRole("listitem")).toHaveCount(1);
  await expect(list.getByRole("link", { name: "Receive P7Q3K" })).toBeVisible();
  await page.getByRole("navigation", { name: "Filament" }).getByRole("link", { name: "Catalog" }).click();
  await expect(page).toHaveURL("/filament/catalog");
});
