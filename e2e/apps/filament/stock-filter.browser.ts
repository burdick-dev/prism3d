import { expect, test } from "@playwright/test";
import { listed, place } from "../../../apps/filament/web/src/my-spools/__tests__/fixtures";
import { fixture, json } from "./api";
import { stockWith } from "./stock";

test("the Spools total clears a conflicting place and search so a shelf spool can be found again", async ({
  context,
  page,
}) => {
  const blue = listed("K7Q2M", "Aqua Blue", { place: place("shelf", "Shelf A", "S42") });
  const stock = stockWith([blue, listed("B3XR9", "Black")]);
  await fixture(context, { "GET /api/filament/spools": json(stock) });
  await page.goto("/filament/spools");
  const search = page.getByRole("searchbox", { name: "Find a spool" });
  const location = page.getByRole("combobox", { name: "Place" });
  const spool = page.getByRole("link", { name: "Aqua Blue", exact: true });
  await expect(spool).toBeVisible();
  await location.selectOption({ label: "Holding" });
  await search.fill("blue shelf");
  await expect(page.getByRole("main").getByRole("listitem")).toHaveCount(0);
  await page.getByRole("button", { name: "Spools 2", exact: true }).click();
  await expect(search).toHaveValue("");
  await expect(location).toHaveValue("");
  await search.fill("blue shelf");
  await expect(spool).toHaveAttribute("href", "/filament/spools/K7Q2M");
  await expect(page.getByRole("main").getByRole("listitem")).toHaveCount(1);
});
