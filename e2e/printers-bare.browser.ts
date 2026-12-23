import { test as base, expect, type Page } from "@playwright/test";
import { type Role, servePrinters } from "./printers-bare-fixture";
import { publishedUrl } from "./release-document";

const test = base.extend<{ role: Role; bare: Awaited<ReturnType<typeof servePrinters>> }>({
  role: ["guest", { option: true }],
  bare: async ({ role }, use) => {
    const fixture = await servePrinters(role);
    try {
      await use(fixture);
    } finally {
      await fixture.close();
    }
  },
});

function observeNetwork(page: Page) {
  const requests: URL[] = [];
  page.on("request", (request) => requests.push(new URL(request.url())));
  return requests;
}

test("the built Guest fleet places real assets and preserves focused card identity as SSE inserts a printer", async ({
  page,
  bare,
}) => {
  const network = observeNetwork(page);
  const stream = page.waitForResponse((response) => new URL(response.url()).pathname === "/api/printers/events");
  await page.goto(bare.origin);
  const fleet = page.getByRole("main");
  const originalCard = fleet.getByRole("article", { name: "Bench Printer" });
  const details = originalCard.getByRole("button", { name: "Show details, Bench Printer" });
  await expect(fleet.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();
  const view = fleet.getByRole("group", { name: "Fleet view" });
  await expect(view.getByRole("button", { name: "Cards" })).toHaveAttribute("aria-pressed", "true");
  await view.getByRole("button", { name: "Compact" }).click();
  await expect(details).toBeVisible();
  await expect(originalCard).toHaveCSS("container-type", "inline-size");
  await expect(originalCard.getByRole("button", { name: "Pause" })).toHaveCount(0);
  await expect(fleet.getByRole("button", { name: "Add printer" })).toHaveCount(0);
  await expect(page.getByRole("navigation")).toHaveCount(0);
  await expect(page.getByRole("link", { name: "Settings" })).toHaveCount(0);

  const entry = await publishedUrl(page, "@prism3d/printers/card");
  expect(network.some(({ pathname }) => pathname === entry)).toBe(true);
  const original = await originalCard.elementHandle();
  const trigger = await details.elementHandle();
  await details.focus();
  await expect(details).toBeFocused();
  expect((await stream).ok()).toBe(true);
  bare.api.addFirst();
  await expect(fleet.getByRole("article").first()).toHaveAccessibleName("Ahead Printer");
  expect(await originalCard.evaluate((card, before) => card === before, original)).toBe(true);
  expect(await details.evaluate((button, before) => button === before, trigger)).toBe(true);
  await expect(details).toBeFocused();

  await details.press("Enter");
  await expect(originalCard.getByRole("button", { name: "Hide details, Bench Printer" })).toBeFocused();
  await originalCard.getByRole("button", { name: /PLA/ }).click();
  await expect(originalCard.getByRole("status", { name: "Filament not installed" })).toBeVisible();
  expect(network.some(({ pathname }) => /^\/(?:api\/)?(?:settings|filament|projects)(?:\/|$)/.test(pathname))).toBe(
    false,
  );
  expect(network.every(({ origin }) => origin === bare.origin)).toBe(true);
  expect(bare.api.controls).toEqual([]);
});

test.describe("Admin", () => {
  test.use({ role: "admin" });

  test("native stop confirmation traps focus, Escape sends nothing, and an explicit confirmation stops the job", async ({
    page,
    bare,
  }) => {
    await page.goto(bare.origin);
    const card = page.getByRole("article", { name: "Bench Printer" });
    const trigger = card.getByRole("button", { name: "Stop", exact: true });
    const dialog = card.getByRole("alertdialog", { name: "Stop the print on Bench Printer?" });
    await trigger.click();
    await expect(dialog.getByRole("button", { name: "Keep printing" })).toBeFocused();
    const stop = dialog.getByRole("button", { name: "Stop print" });
    await page.keyboard.press("Tab");
    await expect(stop).toBeFocused();
    await trigger.evaluate((button) => button.focus());
    await expect(stop).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(trigger).toBeFocused();
    expect(bare.api.controls).toEqual([]);

    await trigger.click();
    await stop.click();
    await expect(dialog).toHaveCount(0);
    await expect(trigger).toHaveCount(0);
    expect(bare.api.controls).toEqual([{ control: "stop" }]);
  });
});
