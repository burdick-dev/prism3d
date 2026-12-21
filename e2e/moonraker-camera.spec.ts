import { expect, type Page, test, type WebSocketRoute } from "@playwright/test";
import { signIn } from "./sign-in";

async function rotatePreview(page: Page) {
  const media = page.getByRole("img", { name: "Live camera" });
  const rotation = page.getByRole("combobox", { name: "Camera rotation" });
  await rotation.selectOption("0");
  await expect(media).toHaveCSS("transform", "matrix(-1, 0, 0, 1, 0, 0)");
  await rotation.selectOption("270");
  await expect(media).toHaveCSS("transform", "matrix(0, 1, 1, 0, 0, 0)");
  await rotation.selectOption("");
  await expect(media).toHaveCSS("transform", "matrix(0, -1, -1, 0, 0, 0)");
}

for (const width of [390, 1356]) {
  test(`Moonraker camera selection and preview at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    const printer = {
      id: "camera-fixture",
      name: "Workshop U1",
      address: "http://printer.local:7125",
      status: "connected",
      model: { id: "snapmaker-u1", name: "Snapmaker U1", protocol: "moonraker", drawing: "toolchanger" },
      job_state: "standby",
      toolheads: [],
      camera: {
        kind: "webrtc",
        mjpeg_fallback: true,
        shown: "Chamber",
        orientation: {
          revision: "test",
          rotation: 90,
          flip_horizontal: true,
          flip_vertical: false,
          aspect_ratio: "4:3",
        },
      },
      camera_choices: {
        source: "automatic",
        automatic: "front",
        cameras: [
          {
            uid: "front",
            name: "Chamber",
            service: "webrtc-camerastreamer",
            enabled: true,
            kind: "webrtc",
            mjpeg_fallback: true,
          },
          { uid: "top", name: "Overhead", service: "rtsp", enabled: true, kind: "rtsp" },
        ],
      },
    };
    let opened = false;
    let relayClosed = false;
    const relays: WebSocketRoute[] = [];
    await page.route("**/api/printers/events", (route) => route.abort());
    await page.route("**/api/printers", (route) => route.fulfill({ json: [printer] }));
    await page.routeWebSocket("**/api/printers/camera-fixture/camera/stream", (socket) => {
      socket.onClose(() => {
        relayClosed = true;
      });
      relays.push(socket);
    });
    await page.route("**/api/printers/camera-fixture/camera/mjpeg", (route) => {
      opened = true;
      return route.fulfill({
        contentType: "image/svg+xml",
        body: '<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300"><rect width="400" height="300" fill="green"/></svg>',
      });
    });
    await signIn(page);
    await page.getByRole("button", { name: "Add printer" }).first().click();
    await expect(page.getByRole("radio", { name: "Automatic" })).toBeChecked();
    await expect(page.getByText("A specific camera")).toHaveCount(0);
    await page.getByRole("button", { name: "Cancel" }).click();
    await page.getByRole("button", { name: "Actions for Workshop U1" }).click();
    await page.getByRole("button", { name: "Edit printer" }).click();
    await expect(page.getByText(/WebRTC · MJPEG fallback/)).toBeVisible();
    expect(opened).toBe(false);
    expect(relays).toHaveLength(0);
    await page.getByRole("button", { name: "Show preview" }).click();
    await expect(page.getByText("WebRTC · through Prism3D")).toBeVisible();
    await expect.poll(() => relays.length).toBe(1);
    expect(opened).toBe(false);
    relays[0].send(JSON.stringify({ codec: "unsupported" }));
    const media = page.getByRole("img", { name: "Live camera" });
    await expect(media).toBeVisible();
    await expect.poll(() => relayClosed).toBe(true);
    await expect(page.getByText("MJPEG · through Prism3D")).toBeVisible();
    await expect(media).toHaveCSS("transform", "matrix(0, -1, -1, 0, 0, 0)");
    const box = await media.boundingBox();
    expect(box && box.width / box.height).toBeCloseTo(0.75, 2);
    await rotatePreview(page);
    expect(relays).toHaveLength(1);
    await page.getByRole("radio", { name: "A specific camera" }).check();
    await page.getByRole("radio", { name: "Overhead" }).check();
    await expect(media).toHaveCount(0);
    await expect(page.getByText(/Anyone in this workshop/)).toBeVisible();
    await page.getByRole("radio", { name: "Disabled" }).check();
    await expect(page.getByText(/Anyone in this workshop/)).toHaveCount(0);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  });
}
