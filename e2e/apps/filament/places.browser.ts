import { expect, type Page, test } from "@playwright/test";
import type { OnePlace, PlaceCard, PlaceForm, Places } from "../../../apps/filament/web/src/data/places";
import type { moveSpool, SpotChoice } from "../../../apps/filament/web/src/data/spool-changes";
import type { SpoolPlace } from "../../../apps/filament/web/src/data/spools";
import { place } from "../../../apps/filament/web/src/places/__tests__/answers";
import { emptyPlaces, emptyStock, expectBody, fixture, json } from "./api";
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

for (const [colorScheme, line] of [
  ["light", "rgb(221, 211, 193)"],
  ["dark", "rgb(61, 69, 82)"],
] as const) {
  test(`the place code frame follows ${colorScheme} mode but its paper stays white`, async ({ context, page }) => {
    await page.emulateMedia({ colorScheme });
    const details: OnePlace = { place: { ...shelf, path: shelf.name }, shelf: emptyStock };
    await fixture(context, { "GET /api/filament/places/SH2": json(details) });
    await page.goto("/filament/places/SH2#place-code");
    const preview = page.getByRole("img", { name: "Place code for Fixture shelf" });
    await expect(preview).toHaveCSS("background-color", "rgb(255, 255, 255)");
    await expect(preview).toHaveCSS("border-top-color", line);
  });
}

test("the place dialog keeps a dark scrim in dark mode", async ({ context, page }) => {
  await page.emulateMedia({ colorScheme: "dark" });
  await fixture(context, { "GET /api/filament/places": json(emptyPlaces) });
  await page.goto("/filament/places");
  await page.getByRole("button", { name: "Add a place" }).click();
  const dialog = page.getByRole("dialog", { name: "Add a place" });
  await expect(dialog).toBeVisible();
  const backdrop = await dialog.evaluate((node) => getComputedStyle(node, "::backdrop").backgroundColor);
  // The same #23262d at 35% behind the dialog and 12% in its shadow.
  expect(backdrop).toBe("color(srgb 0.137255 0.14902 0.176471 / 0.35)");
  await expect(dialog).toHaveCSS("box-shadow", "color(srgb 0.137255 0.14902 0.176471 / 0.12) 0px 12px 32px 0px");
});

test("a shelf's code link focuses its PDF print action", async ({ context, page }) => {
  const details: OnePlace = { place: { ...shelf, path: "Fixture shelf" }, shelf: emptyStock };
  await fixture(context, {
    "GET /api/filament/places": json({ places: [shelf], not_placed: [] } satisfies Places),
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

test("Places adds a shelf and a dryer to Storage", async ({ context, page }) => {
  const saved: PlaceCard[] = [];
  await fixture(context, {
    "GET /api/filament/places": (route) => route.fulfill({ json: { places: saved, not_placed: [] } satisfies Places }),
    "POST /api/filament/places": (route, request) => {
      const next = saved.length === 0 ? shelf : dryer;
      const kind = next === shelf ? "shelf" : "dryer";
      expectBody<PlaceForm>(request, { name: next.name, kind });
      saved.push(next);
      return route.fulfill({ status: 201, json: { code: next.code } });
    },
  });
  await page.goto("/filament/places");
  await addPlace(page, "Fixture shelf", "Shelf");
  await addPlace(page, "Fixture dryer", "Dryer");
  await expect(page.getByRole("region", { name: "Fixture shelf" })).toBeVisible();
  await expect(page.getByRole("region", { name: "Fixture dryer" })).toBeVisible();
});

test("a pending move cannot be canceled and a refused move can be retried", async ({ context, page }) => {
  const held = Promise.withResolvers<void>();
  let current = librarySpool;
  let refuse = true;
  await fixture(context, {
    "GET /api/filament/places": json({ places: [shelf, dryer], not_placed: [] } satisfies Places),
    [`GET /api${spool}`]: (route) => route.fulfill({ json: current }),
    [`PUT /api${spool}/place`]: async (route, request) => {
      expectBody<SpotChoice & { place: Parameters<typeof moveSpool>[1] }>(request, { place: "SH2" });
      if (refuse) {
        await held.promise;
        refuse = false;
        return route.fulfill({ status: 409, json: { error: "The destination changed while the move was pending." } });
      }
      current = { ...librarySpool, place: atShelf };
      return route.fulfill({ json: current });
    },
  });
  await page.goto(spool);
  const where = page.getByRole("region", { name: "Where it is" });
  await expect(where.getByText("Holding", { exact: true })).toBeVisible();
  await where.getByRole("button", { name: "Move" }).click();
  const move = page.getByRole("dialog", { name: /^Move spool / });
  const destination = move.getByRole("radio", { name: "Fixture shelf Shelf", exact: true });
  const submit = move.getByRole("button", { name: "Move", exact: true });
  try {
    await destination.check();
    await submit.click();
    await expect(move.getByRole("button", { name: "Moving…" })).toBeDisabled();
    await page.keyboard.press("Escape");
    await expect(move.getByRole("button", { name: "Cancel" })).toBeDisabled();
    await expect(move).toBeVisible();
  } finally {
    held.resolve();
  }
  await expect(move.getByRole("alert")).toBeVisible();
  await expect(destination).toBeChecked();
  await expect(submit).toBeEnabled();
  await submit.click();
  await expect(move).toBeHidden();
  await expect(where.getByText("Fixture shelf", { exact: true })).toBeVisible();
});
