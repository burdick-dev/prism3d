import { expect, test } from "@playwright/test";
import { openCatalogSpoolForm, saveCatalogSpool } from "./filament-inventory";
import { receiptPhoto } from "./invoice-files";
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

// A Machines slot draft can open in Filament, but saving checks the current shared printer_positions.
test("a Machines slot draft cannot add a spool when that RFID tag is not reported", async ({ page }) => {
  await signIn(page);
  const slot = new URLSearchParams({
    printer,
    slot: "3",
    unit_id: "0",
    unit: "AMS 1",
    tag_kind: "bambu_rfid",
    tag,
    brand: "Bambu Lab",
    product: "PLA Basic",
    material: "PLA",
    color: "#00AE42",
    remaining: "80",
  });
  const untagged = page.waitForResponse("**/api/filament/spools/untagged");
  await page.goto(`/filament/spools/new?${slot}`);
  const spools = (await (await untagged).json()).spools as { color_id: string }[];
  const matched = await page.request.get("/api/filament/printer-slot", { params: Object.fromEntries(slot) });
  const color = (await matched.json()).color?.color_id;
  if (spools.some((spool) => spool.color_id === color)) {
    const which = page.getByRole("dialog", { name: "Which of your spools is this?" });
    await which.getByRole("button", { name: "Add as a new spool" }).click();
  }
  await expect(page.getByRole("textbox", { name: "RFID tag" })).toHaveValue(tag);
  await expect(page.getByRole("textbox", { name: "Remaining now" })).toHaveValue("800 g");
  const answer = page.waitForResponse(
    (response) => new URL(response.url()).pathname === "/api/filament/spools" && response.request().method() === "POST",
  );
  await page.getByRole("button", { name: "Save", exact: true }).click();
  expect((await answer).status()).toBe(409);
  await expect(page.getByRole("alert")).toHaveAttribute("data-error", "add-refused");
  const found = await page.request.get("/api/filament/printer-slot", { params: { tag_kind: "bambu_rfid", tag } });
  await expect(found).toBeOK();
  expect(await found.json()).toMatchObject({ spool: null });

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
          },
        ],
      },
    }),
  );
  await page.getByRole("region", { name: "Tags" }).getByRole("button", { name: "Link from slot…" }).click();
  const dialog = page.getByRole("dialog", { name: "Link an RFID tag" });
  const answer = page.waitForResponse(`**/api/filament/spools/${code}/rfid-tag`);
  await dialog.getByRole("button", { name: "Link H2D A · Position 3" }).click();
  expect((await answer).status()).toBe(409);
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
