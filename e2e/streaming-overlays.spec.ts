import { expect, type Page, test } from "@playwright/test";
import { printerFixture, snapmakerU1 } from "./printer-fixture";
import { signIn } from "./sign-in";

const printer = printerFixture({
  id: "studio",
  name: "Atlas",
  model: snapmakerU1,
  job_state: "printing",
  job_progress: 0.64,
  job_name: "private.gcode",
  nozzle_temp: 218,
  bed_temp: 60,
  remaining_seconds: 4680,
  details: { layer: 192, total_layers: 300 },
  camera: { kind: "usb", shown: "USB camera" },
});

async function builder(page: Page) {
  await signIn(page);
  await page.route("**/api/printers", (route) => route.fulfill({ json: [printer] }));
  await page.goto("/settings?category=printers");
  await page.getByRole("link", { name: "Open streaming overlays" }).click();
  await expect(page.getByRole("heading", { name: "Streaming overlays" })).toBeVisible();
}

for (const width of [390, 1356]) {
  test(`OBS builder previews only selected facts at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await builder(page);
    const artwork = page.locator(".overlay-graphics");
    await expect(artwork.getByText("Atlas")).toBeVisible();
    await expect(artwork.getByText("64%")).toBeVisible();
    await expect(artwork.getByText("private.gcode")).toHaveCount(0);
    await expect(artwork.locator("video, img")).toHaveCount(0);
    await page.getByRole("checkbox", { name: "Include camera video" }).uncheck();
    await page.getByRole("checkbox", { name: "File name" }).check();
    await page.getByRole("button", { name: "Portrait" }).click();
    await page.getByRole("button", { name: "Ribbon" }).click();
    await page.getByRole("combobox", { name: "Text size" }).selectOption("large");
    await expect(artwork.getByText("private.gcode")).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await page.getByRole("button", { name: "View output" }).click();
    const output = page.getByRole("dialog", { name: "View output" });
    await expect(output.getByText("Nozzle 218°C")).toBeVisible();
    expect(await artwork.evaluate((el) => el.clientWidth / el.clientHeight)).toBeCloseTo(9 / 16, 2);
    await output.getByRole("button", { name: "Close" }).click();
  });
}

test("phone Help returns to the overlay source without enabling its preview", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await builder(page);
  const source = page.getByRole("region", { name: "Source", exact: true });
  await source.getByRole("button", { name: "Learn more" }).press("Enter");
  const sheet = page.getByRole("dialog", { name: "Help" });
  await expect(sheet.getByRole("article")).toBeVisible();
  await sheet.getByRole("link", { name: "Open in Help" }).click();
  await expect(page).toHaveURL("/help/printers/overlay-source");
  await page.getByRole("link", { name: "Open Settings →" }).click();
  await expect(source).toBeFocused();
  await expect(page.getByRole("button", { name: "Show preview" })).toBeVisible();
});

test("Open Settings from the one-time browser source article lands on token management", async ({ page }) => {
  await signIn(page);
  await page.goto("/help/printers/overlay-browser-source");
  await page.getByRole("link", { name: "Open Settings →" }).click();
  const tokens = page.getByRole("region", { name: "Overlay tokens" });
  await expect(tokens).toBeFocused();
  await expect(page.getByRole("textbox", { name: "OBS URL" })).toHaveCount(0);
  await tokens.getByRole("button", { name: "Learn more" }).click();
  await expect(page.getByRole("dialog", { name: "Help" }).getByRole("link", { name: "Open in Help" })).toHaveAttribute(
    "href",
    "/help/printers/overlay-tokens",
  );
});

test("a transparent portrait source never asks for workshop access, even with a modified URL", async ({ page }) => {
  const paths: string[] = [];
  page.on("request", (request) => {
    const url = new URL(request.url());
    if (url.pathname.startsWith("/api/")) paths.push(url.pathname + url.search);
  });
  await page.route("**/api/overlay", (route) => route.fulfill({ json: { data: { name: "Atlas" } } }));
  await page.setViewportSize({ width: 1080, height: 1920 });
  await page.goto("/overlay?layout=portrait&video=1&fields=name,file#example");
  await expect(page.locator(".overlay-graphics").getByText("Atlas")).toBeVisible();
  await expect(page.locator("video, img, button, a")).toHaveCount(0);
  for (const node of ["html", "body"])
    await expect(page.locator(node)).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
  expect(await page.locator(".overlay-graphics").boundingBox()).toEqual({ x: 0, y: 0, width: 1080, height: 1920 });
  expect([...new Set(paths)]).toEqual(["/api/overlay"]);
});
