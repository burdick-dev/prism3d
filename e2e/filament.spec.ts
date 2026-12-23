import { expect, test } from "@playwright/test";
import { openCatalogSpoolForm, saveCatalogSpool } from "./filament-inventory";
import { receiptPhoto } from "./invoice-files";
import { required } from "./required";
import { signIn } from "./sign-in";

// The proxy forwards /api/filament/ only when prism3d lets the caller in (ADR 0015).
test("the Filament proxy admits a workshop session and refuses a signed-out visitor", async ({
  page,
  playwright,
  baseURL,
}) => {
  await signIn(page);
  const signedIn = await page.request.get("/api/filament/health");
  expect(signedIn.status()).toBe(200);
  expect(await signedIn.text()).toBe("ok");

  const stranger = await playwright.request.newContext({ ...(baseURL === undefined ? {} : { baseURL }) });
  try {
    expect((await stranger.get("/api/filament/health")).status()).toBe(401);
    expect((await stranger.get("/api/filament/catalog")).status()).toBe(401);
  } finally {
    await stranger.dispose();
  }
});

test("the release shell links to My spools and the installed Filament catalog", async ({ page }) => {
  await signIn(page);
  await page.getByRole("link", { name: "Filament", exact: true }).click();
  await expect(page).toHaveURL("/filament/spools");
  await page.getByRole("link", { name: "Catalog", exact: true }).click();
  await expect(page).toHaveURL("/filament/catalog");
  await expect(page.getByRole("heading", { level: 1, name: "Filament" })).toBeVisible();
});

// Workshop sign-in returns the visitor to the Filament bookmark, including its query.
test("opening the filament app signed out goes through sign-in and back", async ({ page, browser }) => {
  await signIn(page);
  const stranger = await browser.newContext();
  try {
    const visit = await stranger.newPage();
    const search = "/filament/catalog?q=bambu+basic&material=PLA";
    const answer = await visit.request.get(search, { maxRedirects: 0 });
    expect(answer.status()).toBe(302);
    expect(answer.headers()["location"]).toBe(`/login/return${search}`);
    await visit.goto(search);
    await visit.getByRole("link", { name: "Continue with Sandbox" }).click();
    await expect(visit).toHaveURL(search);
    await expect(visit.getByRole("heading", { level: 1, name: "Filament" })).toBeVisible();
  } finally {
    await stranger.close();
  }
});

const printer = "00000000-0000-4000-8000-0000000000e2";
const tag = "00000000000000000000000000000E02";

// Only the saved review is simulated. The real write must check the current Machines report.
test("Filament refuses a saved RFID review when Machines no longer reports its slot", async ({ page }) => {
  await signIn(page);
  const reported = {
    tag_kind: "bambu_rfid",
    tag,
    brand: "Bambu Lab",
    product: "PLA Basic",
    material: "PLA",
    color: "#00AE42",
    remaining: "80",
  };
  const slot = new URLSearchParams({
    printer,
    slot: "3",
    unit_id: "0",
    unit: "AMS 1",
    ...reported,
  });
  const slotApi = "/api/filament/printer-slot";
  const current = await page.request.get(slotApi, { params: Object.fromEntries(slot) });
  await expect(current).toBeOK();
  expect(await current.json()).toMatchObject({ color: null, place: null, placement_review: null });
  const lookup = await page.request.get(slotApi, { params: reported });
  await expect(lookup).toBeOK();
  const preview = await lookup.json();
  const proof = "195b4898-fb2b-48d9-8f9c-ad98dbbec2a7";
  const slotRoute = `**${slotApi}?*`;
  await page.route(slotRoute, (route) => route.fulfill({ json: { ...preview, placement_review: proof } }));

  const untagged = page.waitForResponse("**/api/filament/spools/untagged");
  await page.goto(`/filament/spools/new?${slot}`);
  const spools = (await (await untagged).json()).spools as { color_id: string }[];
  if (spools.some((spool) => spool.color_id === preview.color?.color_id)) {
    const which = page.getByRole("dialog", { name: "Which of your spools is this?" });
    await which.getByRole("button", { name: "Add as a new spool" }).click();
  }
  await expect(page.getByRole("textbox", { name: "RFID tag" })).toHaveValue(tag);
  await expect(page.getByRole("textbox", { name: "Remaining now" })).toHaveValue("800 g");
  const answer = page.waitForResponse(
    (response) => new URL(response.url()).pathname === "/api/filament/spools" && response.request().method() === "POST",
  );
  await page.getByRole("button", { name: "Save", exact: true }).click();
  const refused = await answer;
  expect(refused.request().headers()["x-filament-placement-review"]).toBe(proof);
  expect(refused.status()).toBe(409);
  expect(await refused.json()).toMatchObject({ code: "stale_placement_review" });
  await expect(page.getByRole("alert")).toHaveAttribute("data-error", "stale_placement_review");
  // The same placement without its review also fails; neither request may save the spool.
  const unreviewed = await page.request.post("/api/filament/spools", {
    data: required(refused.request().postDataJSON() ?? undefined, "the reviewed spool request body"),
  });
  expect(unreviewed.status()).toBe(409);
  expect(await unreviewed.json()).toMatchObject({ code: "stale_placement_review" });
  const found = await page.request.get(slotApi, { params: { tag_kind: "bambu_rfid", tag } });
  await expect(found).toBeOK();
  expect(await found.json()).toMatchObject({ spool: null });
  await page.unroute(slotRoute);

  await openCatalogSpoolForm(page);
  await saveCatalogSpool(page);
  await page.getByRole("region", { name: "Tags" }).getByRole("button", { name: "Link from slot…" }).click();
  const dialog = page.getByRole("dialog", { name: "Link an RFID tag" });
  await expect(dialog.getByRole("status", { name: "Loading" })).toBeHidden();
  await expect(dialog.getByRole("listitem")).toHaveCount(0);
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toBeHidden();
});

// A stale list supplies the candidate; the actual write still checks Machines' current report.
test("linking refuses a stale Machines slot and leaves the spool's tags unchanged", async ({ page }) => {
  await signIn(page);
  await openCatalogSpoolForm(page);
  const code = await saveCatalogSpool(page);
  const proof = "64dbae62-8cbd-48d9-84fb-4dc40b45cb41";
  await page.route("**/api/filament/rfid-tags/unlinked", (route) =>
    route.fulfill({
      json: {
        slots: [
          {
            printer,
            unit_id: 0,
            slot: 3,
            holder: null,
            kind: "bambu_rfid",
            value: tag,
            place: "H2D A",
            position: 3,
            filament: "Orange PLA Basic",
            brand: "Bambu Lab",
            placement_review: proof,
          },
        ],
      },
    }),
  );
  const linkRoute = `**/api/filament/spools/${code}/rfid-tag`;
  const held = Promise.withResolvers<void>();
  await page.route(linkRoute, async (route) => {
    await held.promise;
    await route.continue();
  });
  await page.getByRole("region", { name: "Tags" }).getByRole("button", { name: "Link from slot…" }).click();
  const dialog = page.getByRole("dialog", { name: "Link an RFID tag" });
  const answer = page.waitForResponse(linkRoute);
  try {
    await dialog.getByRole("button", { name: "Link H2D A · Position 3" }).click();
    await expect(dialog.getByRole("button", { name: "Cancel" })).toBeDisabled();
    await page.keyboard.press("Escape");
    await expect(dialog).toBeVisible();
  } finally {
    held.resolve();
  }
  const refused = await answer;
  expect(refused.request().headers()["x-filament-placement-review"]).toBe(proof);
  expect(refused.status()).toBe(409);
  expect(await refused.json()).toMatchObject({ code: "stale_placement_review" });
  await expect(dialog.getByRole("alert")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  const spool = await page.request.get(`/api/filament/spools/${code}`);
  await expect(spool).toBeOK();
  expect(await spool.json()).toMatchObject({ tags: [] });
});

// A photo without a parser needs Host AI settings, not an empty Filament model picker.
test("a photo without a provider links to the provider card in General", async ({ page }) => {
  await signIn(page);
  await page.goto("/filament/invoice");
  await expect(page.getByText("No model chosen for reading invoices yet.")).toBeVisible();
  await page.getByLabel("Choose file").setInputFiles(receiptPhoto);

  await expect(page.getByRole("heading", { level: 1, name: "A provider is needed" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "No file sent to AI" })).toBeVisible();
  await page.getByRole("link", { name: "Connect a provider" }).press("Enter");
  await expect(page).toHaveURL("/settings#ai-providers");
  await expect(page.getByRole("region", { name: "AI providers" })).toBeInViewport();
});
