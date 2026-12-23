import { expect, type Page, test } from "@playwright/test";
import { place } from "../../../web/src/filament/__tests__/place-fixtures";
import type { OnePlace } from "../../../web/src/filament/data/places";
import type { SpoolPlace } from "../../../web/src/filament/data/spools";
import { emptyStock, expectBody, fixture, json } from "./api";
import { librarySpool } from "./stock";

const shelf = place("SH2", "Fixture shelf");
const dryer = place("DR5", "Fixture dryer", { kind: "dryer", columns: null, rows: null });
const atShelf: SpoolPlace = {
  code: "SH2",
  name: "Fixture shelf",
  path: "Fixture shelf",
  kind: "shelf",
  column: null,
  row: null,
  position: null,
};
const spool = "/filament/spools/K7Q2M";

test("a shelf's code link focuses its PDF print action", async ({ context, page }) => {
  const details: OnePlace = { place: { ...shelf, path: "Fixture shelf" }, shelf: emptyStock };
  await fixture(context, {
    "GET /api/filament/places": json({ places: [shelf], not_placed: [] }),
    "GET /api/filament/places/SH2": json(details),
  });
  await page.goto("/filament/places");
  await page.getByRole("link", { name: "Code for Fixture shelf" }).click();
  await expect(page).toHaveURL("/filament/places/SH2#place-code");
  await expect(page.getByRole("heading", { level: 1, name: "Fixture shelf" })).toBeVisible();
  const print = page.getByRole("link", { name: "Print place code" });
  await expect(print).toBeFocused();
  await expect(print).toHaveAttribute("href", "/api/filament/labels/places/SH2.pdf");
  await expect(print).toHaveAttribute("target", "_blank");
  await expect(page.getByRole("img", { name: "Place code for Fixture shelf" })).toHaveAttribute(
    "src",
    "/api/filament/labels/places/SH2.png",
  );
});

async function addPlace(page: Page, name: string, kind: string) {
  await page.getByRole("button", { name: "Add a place" }).click();
  const dialog = page.getByRole("dialog", { name: "Add a place" });
  await dialog.getByLabel("Name").fill(name);
  await dialog.getByRole("button", { name: kind, exact: true }).click();
  await dialog.getByRole("button", { name: "Add place" }).click();
  await expect(page.getByRole("region", { name })).toBeVisible();
}

test("Places adds a shelf and dryer and a pending move stays open until its result", async ({ context, page }) => {
  const saved: (typeof shelf)[] = [];
  const held = Promise.withResolvers<void>();
  await fixture(context, {
    "GET /api/filament/places": (route) => route.fulfill({ json: { places: saved, not_placed: [] } }),
    "POST /api/filament/places": (route, request) => {
      const next = saved.length === 0 ? shelf : dryer;
      expectBody(request, { name: next.name, kind: next.kind });
      saved.push(next);
      return route.fulfill({ status: 201, json: { code: next.code } });
    },
    [`GET /api${spool}`]: json(librarySpool),
    [`PUT /api${spool}/place`]: async (route, request) => {
      expectBody(request, { place: "SH2" });
      await held.promise;
      await route.fulfill({ json: { ...librarySpool, place: atShelf } });
    },
  });
  await page.goto("/filament/places");
  await addPlace(page, "Fixture shelf", "Shelf");
  await addPlace(page, "Fixture dryer", "Dryer");
  await page.goto(spool);
  const where = page.getByRole("region", { name: "Where it is" });
  await where.getByRole("button", { name: "Move" }).click();
  const move = page.getByRole("dialog", { name: /^Move spool K7Q2M/ });
  try {
    await move.getByRole("radio", { name: "Fixture shelf" }).check();
    await move.getByRole("button", { name: "Move", exact: true }).click();
    await expect(move.getByRole("button", { name: "Moving…" })).toBeDisabled();
    await page.keyboard.press("Escape");
    await expect(move.getByRole("button", { name: "Cancel" })).toBeDisabled();
    await expect(move).toBeVisible();
  } finally {
    held.resolve();
  }
  await expect(move).toBeHidden();
  await expect(where.getByText("Fixture shelf", { exact: true })).toBeVisible();
});
