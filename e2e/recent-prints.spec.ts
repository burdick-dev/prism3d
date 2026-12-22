import { expect, type Page, test } from "@playwright/test";
import { signIn } from "./sign-in";

const LONG = "ABCDEFGHIJKLMNOPQRSTUVWXYZ".repeat(4);

/** Adds a spool of the first Bambu Lab Basic PLA color, and answers its page's address. */
async function addSpool(page: Page): Promise<string> {
  await page.goto("/filament/catalog?q=bambu+basic&material=PLA");
  await page.getByRole("listitem").first().getByRole("heading", { level: 2 }).getByRole("link").click();
  await page.getByRole("region", { name: "Colors" }).getByRole("link").first().click();
  await page.getByRole("link", { name: "Add a spool", exact: true }).click();
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page).toHaveURL(/\/filament\/spools\/[A-HJKMNP-Z2-9]{5}$/);
  return new URL(page.url()).pathname;
}

/**
 * The sandbox has no Bambu printer to print with, so the spool's answer gains the prints a printer
 * would have left (#12); the page and the service are real.
 */
async function withPrints(page: Page) {
  const at = new Date().toISOString();
  const print = (name: string, state: string, grams: number) => ({
    job_id: name,
    name,
    printer: "H2D Workshop",
    at,
    state,
    progress: 0.4,
    grams,
  });
  await page.route(/\/api\/filament\/spools\/[A-HJKMNP-Z2-9]{5}$/, async (route) => {
    // The page stops a read still on its way when its change stream opens, and reads again, so
    // the answer to a stopped read may be gone before it is changed. The next read is.
    try {
      const response = await route.fetch();
      const spool = await response.json();
      spool.prints = [
        print(LONG, "printing", 42),
        print("Bracket", "finished", 118),
        print("Benchy", "failed", 6),
        print("Swatch", "stopped", 23),
      ];
      await route.fulfill({ response, json: spool });
    } catch (error) {
      if (!String(error).includes("disposed")) throw error;
    }
  });
}

test.afterEach(async ({ page }) => {
  // The change stream can trigger another spool read after the last assertion.
  // Finish its route.fetch() before Playwright disposes the request context.
  await page.unrouteAll({ behavior: "wait" });
});

test("on a phone, Recent prints lists the latest three without the printer, and a long name stays in its column", async ({
  page,
}) => {
  await signIn(page);
  const spool = await addSpool(page);
  await withPrints(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(spool);

  const prints = page.getByRole("region", { name: "Recent prints" });
  const rows = prints.getByRole("listitem");
  await expect(rows).toHaveCount(3);
  // A phone's line under the name is the day and the state, with no printer.
  const line = async () => ((await rows.first().locator("small").textContent()) ?? "").split(" · ");
  await expect.poll(line).toEqual(["Today", "printing"]);
  await expect(rows.first().getByText("42 g", { exact: true })).toBeVisible();
  await expect(prints.getByText("H2D Workshop")).toHaveCount(0);

  // Where the name's text ends, not its box: a word too long for its column spills out of it.
  const textEnd = await rows
    .first()
    .getByText(LONG)
    .evaluate((name) => {
      const range = document.createRange();
      range.selectNodeContents(name);
      return Math.max(...Array.from(range.getClientRects(), (rect) => rect.right));
    });
  const grams = await rows.first().getByText("42 g", { exact: true }).boundingBox();
  if (!grams) throw new Error("the grams are not laid out");
  expect(textEnd).toBeLessThanOrEqual(grams.x);
});
