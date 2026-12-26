import { expect, type Page } from "@playwright/test";
import { bambuOrderEmail } from "./invoice-files";
import { absentSensorRoute, assistant } from "./place-sensors";
import { releaseManifest } from "./release-document";
import { checkSettingsGuides } from "./settings-guides";

const desktop = { width: 1280, height: 900 };
const phone = { width: 390, height: 844 };

/** A missing integration isn't discovered by trying its API. */
export function watchAbsentServices(page: Page) {
  const absent: string[] = [];
  page.on("request", (request) => {
    const { pathname } = new URL(request.url());
    if (
      absentSensorRoute(pathname, false) ||
      /^\/api\/(printers|printer-models|projects|connected-accounts|prusa|filament\/(ai|printer-slot|rfid-tags))\b/.test(
        pathname,
      )
    ) {
      absent.push(pathname);
    }
  });
  return () => expect(absent).toEqual([]);
}

export async function guestNavigation(page: Page) {
  await expect(page).toHaveTitle("Filament by Prism3D");
  expect((await releaseManifest(page)).apps.map(({ id }) => id)).toEqual(["filament", "help", "settings"]);
  await expect(page.getByRole("link", { name: "Help", exact: true })).toHaveAttribute("href", "/help");
  const deepLink = "/settings?category=filament";
  const settings = await page.request.get(deepLink, { maxRedirects: 0 });
  expect(settings.status()).toBe(303);
  expect(settings.headers()["location"]).toBe(`/login?next=${encodeURIComponent(deepLink)}`);
  await expect(page.getByRole("link", { name: /^(Printers|Library|Workspace|Settings)$/ })).toHaveCount(0);
  await expect(page.getByText("In printers", { exact: true })).toHaveCount(0);
  const about = page.getByRole("button", { name: "About Filament" });
  await about.press("Enter");
  await expect(page.getByRole("region", { name: "About Filament" })).toContainText("Filament by Prism3D");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Escape");
  await expect(about).toBeFocused();
  await page.setViewportSize(phone);
  await expect(page.getByRole("main").getByRole("link", { name: "Sign in" })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  const menu = page.getByRole("button", { name: "Menu", exact: true });
  await menu.press("Enter");
  await expect(page.getByRole("link", { name: "Settings" })).toHaveCount(0);
  await expect(page.getByText("Filament by Prism3D", { exact: true }).filter({ visible: true })).toBeVisible();
  await expect(page.getByRole("navigation", { name: "Main" }).getByRole("link", { name: "Sign in" })).toBeVisible();
  await expect(page.getByRole("navigation", { name: "Main" }).getByRole("link", { name: "Help" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(menu).toBeFocused();
  await page.setViewportSize(desktop);
}

async function phoneImport(page: Page) {
  await page.setViewportSize(phone);
  const start = page.getByRole("region", { name: "Start your filament inventory" });
  await start.getByRole("link", { name: "Import spools" }).click();
  await page.getByRole("radio", { name: /^3D Filament Profiles/ }).check();
  await page.getByLabel("Choose a file", { exact: true }).setInputFiles({
    name: "collection-of-filaments-from-the-old-inventory.csv",
    mimeType: "text/csv",
    buffer: Buffer.from(
      "short_code,brand,material,material_type,color,location,remaining_grams\n" +
        "abc,Acme,PLA,Matte,Moss,Shelf: Collection of samples from suppliers,640\n",
    ),
  });
  for (const [index, name] of ["Next: filaments", "Next: places", "Next: check", "Import 1 spool"].entries()) {
    const action = page.getByRole("button", { name, exact: true });
    await expect(action).toBeEnabled();
    await expect(page.getByText(`${index + 1} of 4 ·`, { exact: false })).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), name).toBe(true);
    if (index < 3) await action.click();
  }
  await page.getByRole("link", { name: "← My spools" }).click();
  await expect(page.getByRole("heading", { name: "Start your filament inventory" })).toBeVisible();
  await page.setViewportSize(desktop);
}

export async function vendorInvoice(page: Page, prefix = "") {
  await page.goto(`${prefix}/filament/invoice`);
  await expect(page.getByRole("heading", { name: "Choose one purchase document" })).toBeVisible();
  await page.getByLabel("Choose file").setInputFiles(await bambuOrderEmail());
  await expect(page.getByRole("heading", { name: "Bambu Lab parser · No AI · order.eml" })).toBeVisible();
  await page.getByRole("link", { name: "Cancel" }).click();
}

async function personalSettings(page: Page) {
  const providers = page.getByRole("region", { name: "AI providers" });
  await expect(providers).toContainText("Your profile");
  await expect(providers).toContainText(/no settings key/i);
  await expect(providers.getByRole("button", { name: "Add a provider" })).toBeEnabled();
  const categories = page.getByRole("navigation", { name: "Settings categories" });
  await expect(categories.getByRole("link")).toHaveText(["General", "Filament", "Storage"]);
  await categories.getByRole("link", { name: "General" }).press("Tab");
  const filament = categories.getByRole("link", { name: "Filament" });
  await expect(filament).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL("/settings?category=filament");
  const invoice = page.getByRole("region", { name: "Invoice reading" });
  await expect(invoice).toContainText("Your profile");
  await expect(invoice.getByRole("link", { name: "Connect a provider" })).toBeVisible();
  return categories;
}

export async function adminSettings(page: Page) {
  await expect(page.getByText("Start your filament inventory", { exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: "Add a custom spool" })).toBeVisible();
  await phoneImport(page);
  await vendorInvoice(page);
  await page.getByRole("link", { name: "Places", exact: true }).click();
  await expect(page.getByRole("region", { name: "Holding" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Printers" })).toHaveCount(0);
  await page.getByRole("link", { name: "Settings" }).click();
  await expect(page.getByRole("heading", { name: "Network" })).toBeVisible();
  await checkSettingsGuides(page);
  await expect(page.getByRole("button", { name: "Create invite code" })).toBeVisible();
  await expect(page.getByRole("link", { name: /^(Printers|Library|Workspace)$/ })).toHaveCount(0);
  const categories = await personalSettings(page);
  const filament = categories.getByRole("link", { name: "Filament" });
  await expect(page.getByRole("heading", { name: "Filament API clients" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Spoolman-compatible API" })).toBeVisible();
  await categories.getByRole("link", { name: "Storage" }).click();
  await expect(page.getByRole("button", { name: "Check all" })).toBeEnabled();
  await expect(page.getByRole("button", { name: "New projects" })).toHaveCount(0);
  await filament.click();
  await expect(page.getByRole("button", { name: "Register a client" })).toHaveCount(0);
  await page.getByRole("button", { name: "Add an address" }).click();
  const draft = page.getByRole("textbox", { name: "Address", exact: true });
  await draft.fill("192.0.2.5");
  await categories.getByRole("link", { name: "General" }).click();
  await filament.click();
  await expect(draft).toHaveValue("192.0.2.5");
  await page.reload();
  await expect(filament).toHaveAttribute("aria-current", "page");
  await expect(page.getByRole("button", { name: "Add an address" })).toBeVisible();
  await page.goto("/settings#cameras-view");
  await expect(categories.getByRole("link", { name: "General" })).toHaveAttribute("aria-current", "page");
  await expect(categories.getByRole("link", { name: "Printers" })).toHaveCount(0);
}

export async function memberSettings(page: Page) {
  await page.setViewportSize(phone);
  await page.getByRole("button", { name: "Menu", exact: true }).press("Enter");
  await page.getByRole("link", { name: "Settings" }).press("Enter");
  await expect(page.getByRole("heading", { name: "Appearance" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "My devices" })).toBeVisible();
  const devices = page.getByRole("region", { name: "My devices" });
  const recovery = devices.getByRole("button", { name: "Help for Account recovery" });
  await recovery.press("Enter");
  await expect(devices.getByRole("tooltip")).toHaveAttribute(
    "id",
    (await recovery.getAttribute("aria-describedby")) ?? "",
  );
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  const sheet = page.getByRole("dialog", { name: "Help" });
  await expect(sheet.getByRole("link", { name: "Open in Help" })).toHaveAttribute(
    "href",
    "/help/settings/people#recover-your-profile",
  );
  await expect(sheet.getByRole("article").locator("#recover-your-profile")).toBeInViewport();
  await page.keyboard.press("Escape");
  await expect(recovery).toBeFocused();
  await expect(page.getByRole("button", { name: "Recovery code" })).toBeVisible();
  const keys = page.getByRole("list", { name: "Grace's passkeys" });
  await keys.getByRole("button", { name: "Rename" }).click();
  await keys.getByRole("textbox", { name: "Passkey name" }).fill("Phone");
  await keys.getByRole("button", { name: "Save" }).click();
  await expect(keys.getByText("Phone", { exact: true })).toBeVisible();
  await page.reload();
  await expect(keys.getByText("Phone", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "Create invite code" })).toHaveCount(0);
  await expect(page.getByRole("heading", { name: /^(People|Network|Sign-in)$/ })).toHaveCount(0);
  await expect(assistant(page)).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Add sensor" })).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  await personalSettings(page);
  const invoiceHelp = page.getByRole("region", { name: "Invoice reading" }).getByRole("button", { name: "Learn more" });
  await invoiceHelp.press("Enter");
  await expect(sheet.getByRole("link", { name: "Open in Help" })).toHaveAttribute(
    "href",
    "/help/filament/invoice-reading",
  );
  await expect(sheet.getByRole("article")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(invoiceHelp).toBeFocused();
  await expect(page.getByRole("heading", { name: /^(Filament API clients|Spoolman-compatible API)$/ })).toHaveCount(0);
  await expect(page.getByRole("button", { name: /^(Register a client|Add an address)$/ })).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  await page.getByRole("link", { name: "Connect a provider" }).press("Enter");
  await expect(page).toHaveURL("/settings#ai-providers");
  await expect(page.getByRole("region", { name: "AI providers" })).toBeVisible();
}
