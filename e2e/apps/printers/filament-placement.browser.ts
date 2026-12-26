import { expect, type Page } from "@playwright/test";
import type { SlotPlace } from "../../../apps/printers/web/src/elements/filament/slot-inventory";
import { publishedElement } from "../../../host/web/src/release-manifest";
import { publishedUrl, releaseManifest } from "../../release-document";
import { remainingWeight } from "../../spool-reading";
import { test } from "./browser-stream";
import { card, printer, scope, workshopApi } from "./workshop-fixture";

async function setupPrinterWithSlot(page: Page) {
  await workshopApi(page, () => [
    printer("atlas", "Atlas", {
      slots: [{ index: 1, loaded: true, material: "PLA", color: null, external: true, holder: "external:1" }],
    }),
  ]);
}

async function openSlot(page: Page) {
  const atlas = card(page, "Atlas");
  await atlas.getByRole("button", { name: "Ext 1 PLA", exact: true }).click();
  return atlas.getByRole("region", { name: "Filament in External 1", exact: true });
}

for (const [colorScheme, color, text, wash] of [
  ["light", "#0056B8", "rgb(255, 255, 255)", "color(srgb 1 0.992157 0.972549 / 0.18)"],
  ["dark", "#F8F81C", "rgb(35, 38, 45)", "color(srgb 0.137255 0.14902 0.176471 / 0.08)"],
  ["dark", null, "rgb(236, 238, 241)", "color(srgb 1 0.992157 0.972549 / 0.18)"],
] as const) {
  test(`filament title and brand for ${color ?? "unreported color"} in ${colorScheme} mode`, async ({ page }) => {
    await page.emulateMedia({ colorScheme });
    const filament = {
      brand: "Fixture Brand",
      name: "PLA",
      color_name: null,
      id: null,
      nozzle_min: null,
      nozzle_max: null,
      k: null,
    };
    await workshopApi(page, () => [
      printer("atlas", "Atlas", {
        slots: [{ index: 1, loaded: true, material: "PLA", color, external: true, holder: "external:1", filament }],
      }),
    ]);
    await page.goto("/");
    const details = await openSlot(page);
    await expect(details.getByRole("heading")).toHaveCSS("color", text);
    const brand = details.getByText(filament.brand, { exact: true });
    await expect(brand).toHaveCSS("color", text);
    await expect(brand).toHaveCSS("background-color", wash);
  });
}

test("without Filament the real printer card keeps its slot details and makes no Filament requests", async ({
  page,
}) => {
  const requests: string[] = [];
  page.on("request", (request) => {
    const { pathname } = new URL(request.url());
    if (
      pathname === "/filament" ||
      pathname.startsWith("/filament/") ||
      pathname.startsWith("/api/filament/") ||
      pathname.startsWith("/published/stand-in/filament/")
    ) {
      requests.push(pathname);
    }
  });
  await setupPrinterWithSlot(page);
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();
  expect((await releaseManifest(page)).apps.map(({ id }) => id)).toEqual(["printers"]);
  await expect(page.getByRole("navigation", { name: "Main" })).toHaveCount(0);
  await expect(page.getByRole("link", { name: "Settings", exact: true })).toHaveCount(0);
  const details = await openSlot(page);
  await expect(details.getByLabel("Filament not installed", { exact: true })).toBeVisible();
  await expect(details.getByRole("link", { name: "Open spool →", exact: true })).toHaveCount(0);
  expect(requests).toEqual([]);
});

const spool = { code: "ABCDE", color_name: "Tangerine", remaining_weight_grams: 800 };
const spoolPage = `/filament/spools/${spool.code}`;
const bareWithPeer = "/?filament=stand-in";

async function usePlacedSpool(page: Page) {
  await setupPrinterWithSlot(page);
  const place: Omit<SlotPlace, "placementReview"> = { code: "FLOOR", name: "Atlas external one", position: null };
  await page.route("**/api/filament/printer-slot?*", (route) => {
    const request = route.request();
    if (request.method() !== "GET") return route.fallback();
    if (request.headers()["x-filament-if-profile"] !== scope) return route.fulfill({ status: 412 });
    const params = new URL(request.url()).searchParams;
    if (params.get("printer") !== "atlas" || params.get("holder") !== "external:1") {
      return route.fulfill({ status: 404 });
    }
    return route.fulfill({ json: { spool: null, placed: spool, place, placement_review: null } });
  });
}

test("a printer slot uses the stand-in publication and refreshes its weight without navigation", async ({
  page,
  stream,
}) => {
  await usePlacedSpool(page);
  let grams = 800;
  await page.route(`**/api${spoolPage}`, (route) =>
    route.fulfill({ json: { code: spool.code, color: { name: "Tangerine" }, remaining_grams: grams } }),
  );
  await page.route("**/api/filament/events", (route) =>
    route.fulfill({ status: 307, headers: { location: stream.url } }),
  );
  const connected = page.waitForResponse(stream.url);
  await page.goto(bareWithPeer);
  const details = await openSlot(page);
  await expect(details.getByRole("link", { name: "Open spool →" })).toHaveAttribute("href", spoolPage);
  await expect(remainingWeight(details)).toHaveAttribute("value", "800");
  expect((await connected).headers()["content-type"]).toBe("text/event-stream");
  const navigations: string[] = [];
  page.on("framenavigated", (frame) => {
    if (frame === page.mainFrame()) navigations.push(frame.url());
  });
  grams = 642.5;
  stream.publish("spools", { ids: [spool.code] });
  await expect(remainingWeight(details)).toHaveAttribute("value", "642.5");
  expect(navigations).toEqual([]);
});

test("a broken Filament publication leaves the printer usable and recovers on reload", async ({ page }) => {
  await usePlacedSpool(page);
  await page.route(`**/api${spoolPage}`, (route) =>
    route.fulfill({ json: { code: spool.code, color: { name: "Tangerine" }, remaining_grams: 800 } }),
  );
  await page.goto(bareWithPeer);
  const publication = publishedElement(await releaseManifest(page), "filament", "filament-spool");
  if (!publication) throw new Error("The bare host did not publish the Filament stand-in");
  const filamentAsset = await publishedUrl(page, publication.module);
  const module = new URL(filamentAsset, page.url());
  expect(module.origin).toBe(new URL(page.url()).origin);
  await page.route(module.href, (route) => route.fulfill({ status: 503 }));
  const details = await openSlot(page);
  const unavailable = details.getByRole("alert", { name: "Filament unavailable", exact: true });
  const link = details.getByRole("link", { name: "Open spool →" });
  await expect(unavailable).toBeVisible();
  await expect(link).toHaveCount(0);
  const hideDetails = card(page, "Atlas").getByRole("button", { name: "Hide details, Atlas" });
  await expect(hideDetails).toBeEnabled();

  await page.unroute(module.href);
  await page.reload();
  await openSlot(page);
  await expect(unavailable).toHaveCount(0);
  await expect(remainingWeight(details)).toHaveAttribute("value", "800");
  await expect(link).toHaveAttribute("href", spoolPage);
});
