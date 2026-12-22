import { expect, type Page, test, type WebSocketRoute } from "@playwright/test";
import { required } from "./required";
import { signIn } from "./sign-in";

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
    const printer = {
      id: "usb-fixture",
      name: "USB fixture",
      address: "http://printer.invalid",
      status: "connected",
      model: { id: "snapmaker-u1", name: "Snapmaker U1", protocol: "moonraker", drawing: "toolchanger" },
      job_state: "standby",
      toolheads: [],
      camera_choices: { source: "disabled", cameras: [], automatic: null },
    };
    const saves: Record<string, unknown>[] = [];
    let connected = false;
    const connections: WebSocketRoute[] = [];
    await page.route("**/api/printers/events", (route) => route.abort());
    await page.route("**/api/printers", (route) => route.fulfill({ json: [printer] }));
    await page.route(`**${inventory}`, (route) => route.fulfill({ json: { devices: connected ? [device] : [] } }));
    await page.route("**/api/printers/usb-fixture", (route) => {
      saves.push(route.request().postDataJSON());
      Object.assign(printer, {
        camera: { kind: "usb", shown: "USB camera", revision: "first" },
        camera_config: { custom: false, kind: "auto", usb_id: device.id },
        camera_choices: { ...printer.camera_choices, source },
      });
      return route.fulfill({ status: 204 });
    });
    await page.routeWebSocket("**/api/printers/usb-fixture/camera/stream", (socket) => {
      connections.push(socket);
    });
    await signIn(page);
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

async function setFrameRate(page: Page, fps: number) {
  await page.goto("/settings?category=printers");
  const control = page.getByRole("combobox", { name: "Maximum frame rate" });
  const saved = page.waitForResponse(
    (response) => response.url().endsWith("/api/printers/camera-preferences") && response.request().method() === "PUT",
  );
  await control.selectOption(String(fps));
  expect((await saved).status()).toBe(204);
  await page.reload();
  await expect(control).toHaveValue(String(fps));
  await page.goto("/");
}

async function broadcast(page: Page, id: string) {
  await page.goto("/settings?category=printers&view=overlays");
  await page.getByRole("combobox", { name: "Printer", exact: true }).selectOption(id);
  await page.getByRole("button", { name: "Show preview" }).click();
  await expect
    .poll(() => page.locator(".overlay-media img").evaluate((el: HTMLImageElement) => el.naturalWidth))
    .toBe(640);
  await page.getByRole("button", { name: "Create OBS link" }).click();
  await page.getByRole("textbox", { name: "Label" }).fill("Studio broadcast");
  await page.getByRole("button", { name: "Create link", exact: true }).click();
  const url = await page.getByRole("textbox", { name: "OBS URL" }).inputValue();
  const obs = await page
    .context()
    .browser()
    ?.newPage({ viewport: { width: 1920, height: 1080 } });
  if (!obs) throw new Error("Expected a fresh browser context");
  try {
    const streams: string[] = [];
    obs.on("websocket", (socket) => streams.push(new URL(socket.url()).pathname));
    await obs.goto(url);
    const image = obs.locator(".overlay-media img");
    await expect(obs.getByText("USB fixture")).toBeVisible();
    await expect.poll(() => image.evaluate((el: HTMLImageElement) => el.naturalWidth)).toBe(640);
    await expect(image).toHaveCSS("transform", "matrix(0, 1, -1, 0, 0, 0)");
    expect(streams).toEqual(["/api/overlay/stream"]);
    await page.getByRole("tab", { name: "Overlay tokens" }).click();
    await page.getByRole("button", { name: "Revoke Studio broadcast" }).click();
    await page.getByRole("button", { name: "Revoke link" }).click();
    await expect(page.getByText("USB fixture · Revoked")).toBeVisible();
    await expect(obs.locator(".overlay-graphics")).toHaveCount(0);
    await expect(obs.getByText("USB fixture")).toHaveCount(0);
  } finally {
    await obs.close();
  }
  await page.goto("/");
}

// Run against the isolated E2E workshop with compose.camera-test.yaml.
// No route mocks: exercise inventory, saving, FFmpeg and the JPEG relay.
if (process.env["PRISM3D_E2E_USB_PATTERN"] === "true") {
  test("the host test pattern plays through the actual USB relay", async ({ page }) => {
    await signIn(page);
    await setFrameRate(page, 2);
    const catalog = await page.request.get(inventory);
    expect(catalog.status()).toBe(200);
    const { devices } = await catalog.json();
    expect(devices).toHaveLength(1);
    expect(devices[0].name).toBe("USB test pattern");
    await page.getByRole("button", { name: "Add printer" }).first().click();
    await page.getByLabel("Printer name").fill("USB fixture");
    await page.getByLabel("Address", { exact: true }).fill("127.0.0.1:9090");
    await page.getByLabel("API key").fill("idle-token");
    await page.getByRole("radio", { name: "USB camera" }).check();
    await page.getByRole("combobox", { name: "USB device" }).selectOption({ label: "USB test pattern" });
    await page.getByRole("button", { name: "Test camera" }).click();
    await expect(page.getByText(/640 × 360/)).toBeVisible();
    const rotation = page.getByRole("combobox", { name: "Camera rotation" });
    await rotation.selectOption("90");
    await page.getByRole("button", { name: "Connect" }).click();
    const camera = page.getByRole("button", { name: "Camera on USB fixture" });
    const frames: number[] = [];
    page.on("websocket", (socket) => {
      if (socket.url().endsWith("/camera/stream?fps=2")) {
        socket.on("framereceived", () => frames.push(Date.now()));
      }
    });
    await camera.click();
    const image = page.getByRole("img", { name: "Live camera" });
    await expect
      .poll(() => image.evaluate((el: HTMLImageElement) => [el.naturalWidth, el.naturalHeight]))
      .toEqual([640, 360]);
    await expect(image).toHaveCSS("transform", "matrix(0, 1, -1, 0, 0, 0)");
    await expect(page.getByText("USB camera · through Prism3D · Up to 2 fps")).toBeVisible();
    await expect.poll(() => frames.length).toBeGreaterThanOrEqual(4);
    expect(required(frames[3], "a fourth frame") - required(frames[0], "a first frame")).toBeGreaterThanOrEqual(1300);
    const printers = await (await page.request.get("/api/printers")).json();
    const printer = printers.find((p: { name: string }) => p.name === "USB fixture");
    expect(printer.camera.kind).toBe("usb");
    const route = `/api/printers/${printer.id}/camera/snapshot`;
    const frame = async () => {
      const response = await page.request.get(route);
      expect(response.headers()["content-type"]).toBe("image/jpeg");
      expect(response.headers()["cache-control"]).toBe("no-store");
      return response.body();
    };
    const first = await frame();
    await expect.poll(async () => (await frame()).equals(first)).toBe(false);
    await camera.click();
    await broadcast(page, printer.id);
    await edit(page);
    await expect(rotation).toHaveValue("90");
    await expect(page.getByRole("combobox", { name: "USB device" })).toHaveValue(devices[0].id);
    await page.getByRole("radio", { name: "Disabled" }).check();
    await page.getByRole("button", { name: "Save changes" }).click();
    await expect(page.getByRole("heading", { name: "USB fixture" })).toBeVisible();
    await expect(camera).toHaveCount(0);
    expect((await page.request.get(route)).status()).toBe(404);
    await setFrameRate(page, 0);
  });
}
