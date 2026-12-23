import { expect, type Page, test } from "@playwright/test";
import { printerFixture } from "./printer-fixture";
import { signIn } from "./sign-in";

for (const width of [390, 1356]) {
  test(`a preparation warning is advisory and only shown before layer one at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const printer = printerFixture({
      id: "atlas",
      name: "Atlas",
      model: {
        id: "bambu-x1c",
        name: "Bambu Lab X1 Carbon",
        brand: "Bambu Lab",
        description: "Enclosed CoreXY",
        protocol: "bambu",
        drawing: "enclosed",
      },
      status: "connected",
      job_state: "printing",
      job_name: "Bracket.3mf",
      details: { preparing: "Heating the bed", layer: 0, total_layers: 26 },
      preparation_result: "change",
    });
    await page.route("**/api/printers/events", (route) => route.abort());
    await page.route("**/api/printers", (route) => route.fulfill({ json: [printer] }));
    await signIn(page);
    const warning = page.getByRole("status", { name: "Automatic plate check" });
    const outcome = warning.getByRole("paragraph");
    await expect(outcome).toHaveAttribute("data-result", "change");
    await expect(outcome).toHaveAttribute("data-warning", "true");
    await expect(warning.getByRole("button")).toHaveCount(0);
    await expect(page.getByText("Heating the bed")).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    printer.details.layer = 1;
    await page.reload();
    await expect(page.getByRole("article", { name: "Atlas" })).toBeVisible();
    await expect(warning).toHaveCount(0);
  });
}

async function calibrate(page: Page) {
  await page.getByRole("button", { name: "Take new photo" }).click();
  const corner = page.getByRole("button", { name: "Corner 1", exact: true });
  await expect(corner).toBeVisible();
  const before = await corner.boundingBox();
  if (!before) throw new Error("Missing corner handle");
  await corner.press("ArrowRight");
  await expect.poll(async () => (await corner.boundingBox())?.x).toBeGreaterThan(before.x);
  const x = before.x + before.width / 2;
  const y = before.y + before.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 18, y + 12, { steps: 3 });
  await page.mouse.up();
  await expect.poll(async () => (await corner.boundingBox())?.y).toBeGreaterThan(before.y + 5);
  await page.getByRole("textbox", { name: "Reference name" }).fill("Daylight");
  const add = page.getByRole("button", { name: "Add empty reference" });
  await expect(add).toBeDisabled();
  await page.getByRole("checkbox", { name: /I inspected the plate/ }).check();
  await add.click();
  await expect(page.getByRole("button", { name: "View Daylight" })).toBeVisible();
}

// Real persisted references and JPEG relay. No host camera or printer is mounted.
if (process.env["PRISM3D_E2E_USB_PATTERN"] === "true") {
  test("compare the USB pattern against an inspected reference on desktop and phone", async ({ page }) => {
    await signIn(page);
    const { devices } = await (await page.request.get("/api/printers/usb-cameras")).json();
    expect(devices[0].name).toBe("USB test pattern");
    const saved = await page.request.post("/api/printers", {
      data: {
        name: "Plate fixture",
        address: "127.0.0.1:9090",
        token: "idle-token",
        model: "snapmaker-u1",
        camera_source: `usb:${devices[0].id}`,
      },
    });
    expect(saved.status()).toBe(201);
    await page.reload();
    await page.getByRole("button", { name: "Actions for Plate fixture" }).click();
    await page.getByRole("link", { name: "Plate check" }).click();
    const automatic = page.getByRole("checkbox", { name: "Check plate automatically before printing" });
    await expect(automatic).toBeDisabled();
    await calibrate(page);
    await expect(automatic).not.toBeChecked();
    await automatic.click();
    await expect(page.getByText("Automatic plate check setting saved.")).toBeVisible();
    await expect(automatic).toBeChecked();
    await page.reload();
    await page.getByRole("button", { name: "Check now" }).click();
    // The generated pattern moves; the precise changed fraction depends on timing.
    await expect(page.getByRole("heading", { name: /No obvious change|Possible obstruction/ })).toBeVisible();
    await page.getByRole("button", { name: "Reference", exact: true }).click();
    await page.setViewportSize({ width: 390, height: 900 });
    await page.getByRole("button", { name: "Changes", exact: true }).click();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await page.getByRole("button", { name: "Calibration", exact: true }).click();
    await expect(automatic).toBeChecked();
    const remove = page.getByRole("button", { name: "Remove Daylight" });
    await remove.click();
    await page.getByRole("button", { name: "Confirm removal" }).click();
    await expect(page.getByText("Empty reference removed.")).toBeVisible();
    await expect(remove).toHaveCount(0);
    await page.reload();
    await expect(page.getByText("No empty references yet.")).toBeVisible();
    await expect(automatic).not.toBeChecked();
    await expect(automatic).toBeDisabled();
    await expect(remove).toHaveCount(0);
  });
}
