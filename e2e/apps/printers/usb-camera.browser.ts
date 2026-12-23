import { expect, type Page, test, type WebSocketRoute } from "@playwright/test";
import { printerFixture, snapmakerU1 } from "../../printer-fixture";
import { required } from "../../required";
import { openWorkshop } from "./workshop-fixture";

const inventory = "/api/printers/usb-cameras";
const device = { id: "1a97ce2a-b56c-5a2c-bac5-659621fe5d0b", name: "Bench camera" };
const source = `usb:${device.id}`;

async function edit(page: Page) {
  await page.getByRole("button", { name: "Actions for USB fixture" }).click();
  await page.getByRole("button", { name: "Edit printer" }).click();
}

for (const width of [390, 1356]) {
  test(`USB selection is explicit and an unplugged camera stays selected at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    const cameraChoices = { cameras: [], automatic: null };
    const printer = printerFixture({
      id: "usb-fixture",
      name: "USB fixture",
      status: "connected",
      model: snapmakerU1,
      job_state: "standby",
      camera_choices: { ...cameraChoices, source: "disabled" },
    });
    const saves: Record<string, unknown>[] = [];
    let connected = false;
    const connections: WebSocketRoute[] = [];
    await page.route("**/api/printers/events", (route) => route.abort());
    await page.route("**/api/printers", (route) => route.fulfill({ json: [printer] }));
    await page.route(`**${inventory}`, (route) => route.fulfill({ json: { devices: connected ? [device] : [] } }));
    await page.route("**/api/printers/usb-fixture", (route) => {
      saves.push(route.request().postDataJSON());
      printer.camera = { kind: "usb", shown: "USB camera", revision: "first" };
      printer.camera_config = { custom: false, kind: "auto", usb_id: device.id };
      printer.camera_choices = { ...cameraChoices, source };
      return route.fulfill({ status: 204 });
    });
    await page.routeWebSocket("**/api/printers/usb-fixture/camera/stream", (socket) => {
      connections.push(socket);
    });
    await openWorkshop(page);
    await edit(page);
    const usb = page.getByRole("radio", { name: "USB camera" });
    await usb.check();
    await expect(page.getByText(/No USB cameras found/)).toBeVisible();
    connected = true;
    await page.getByRole("button", { name: "Refresh", exact: true }).click();
    const select = page.getByRole("combobox", { name: "USB device" });
    await expect(select).toHaveValue("");
    await select.selectOption({ label: device.name });
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await page.getByRole("button", { name: "Save changes" }).click();
    const camera = page.getByRole("button", { name: "Camera on USB fixture" });
    await expect(camera).toBeVisible();
    expect(saves[0]).toMatchObject({ camera_source: source });
    expect(saves[0]).not.toHaveProperty("camera");
    expect(connections).toHaveLength(0);
    await camera.click();
    await expect.poll(() => connections.length).toBe(1);
    const frame = await page.evaluate(() => document.createElement("canvas").toDataURL("image/jpeg").split(",")[1]);
    const connection = required(connections[0], "the camera stream");
    connection.send(Buffer.from(required(frame, "an encoded JPEG"), "base64"));
    await expect(page.getByText("Live", { exact: true })).toBeVisible();
    connected = false;
    await connection.close();
    await expect(page.getByText(/USB camera unavailable/)).toBeVisible();
    await expect(page.getByText("Live", { exact: true })).toHaveCount(0);
    await expect(page.getByRole("img", { name: "Live camera" })).toHaveCount(0);
    await camera.click();
    await edit(page);
    await expect(usb).toBeChecked();
    await expect(page.getByText(/The saved USB camera is unavailable/)).toBeVisible();
    await page.getByRole("button", { name: "Save changes" }).click();
    await expect(camera).toBeVisible();
    expect(saves[1]).not.toHaveProperty("camera_source");
    expect(connections).toHaveLength(1);
  });
}
