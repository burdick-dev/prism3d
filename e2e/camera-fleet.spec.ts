import { expect, type Page, test } from "@playwright/test";
import type { Rotation } from "../apps/printers/web/src/fleet-data/camera";
import type { Camera } from "../apps/printers/web/src/fleet-data/printers";
import { printerFixture, snapmakerU1 } from "./printer-fixture";
import { signIn } from "./sign-in";

const frame =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 90"><rect width="160" height="90" fill="#655851"/><rect x="28" y="24" width="104" height="42" fill="#e1944d"/></svg>';
const camera: Camera = { kind: "mjpeg", shown: "http://printer.example/camera" };

async function useCameraFleet(page: Page, liveFeeds: "limited" | "paused" = "limited", rotation?: Rotation) {
  const printer = { model: snapmakerU1, bed_temp: 60, light_on: false, status: "connected", job_state: "standby" };
  await page.route("**/api/printers", (route) =>
    route.fulfill({
      json: [
        printerFixture({ ...printer, id: "atlas", name: "Atlas", camera, job_state: "printing", job_progress: 0.62 }),
        printerFixture({
          ...printer,
          id: "lab",
          name: "Lab",
          camera,
          ...(rotation === undefined ? {} : { camera_rotation: rotation }),
          job_state: "printing",
          job_progress: 0.41,
        }),
        printerFixture({ ...printer, id: "core", name: "Core One", camera: null }),
      ],
    }),
  );
  await page.route("**/api/printers/events", (route) => route.abort());
  await page.route("**/api/printers/*/camera/{mjpeg,snapshot}", (route) =>
    route.fulfill({ contentType: "image/svg+xml", body: frame }),
  );
  await page.route("**/api/printers/camera-preferences", (route) =>
    route.fulfill({
      json: {
        profile_scope: "67156da3-620e-499c-889b-8359d95ddd16",
        live_feeds: liveFeeds,
        max_live_feeds: 1,
        snapshot_interval_seconds: 5,
        show_without_camera: true,
      },
    }),
  );
  await signIn(page);
  await page.getByRole("button", { name: "Cameras", exact: true }).click();
}

test("Cameras limits live feeds, can replace the floating viewer, and docks when closed", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const commands: string[] = [];
  page.on("request", (request) => {
    if (request.method() === "POST" && request.url().endsWith("/controls")) commands.push(request.url());
  });
  await useCameraFleet(page, "limited", 90);
  const atlas = cameraCard(page, "Atlas");
  const lab = cameraCard(page, "Lab");
  await expect(lab.getByRole("img", { name: "Snapshot from Lab" })).toBeVisible();
  await expect(lab.getByRole("img", { name: "Snapshot from Lab" })).toHaveCSS("transform", "matrix(0, 1, -1, 0, 0, 0)");
  await expect(lab.getByText(/Snapshot · \d+ s ago/)).toBeVisible();
  await expect(atlas.getByRole("img", { name: "Live camera" })).toBeVisible();
  await atlas.getByRole("button", { name: "Float camera, Atlas" }).click();
  await expect(atlas.getByText("Playing in floating view")).toBeVisible();
  const viewer = page.getByRole("region", { name: "Atlas camera", exact: true });
  await expect(viewer.getByRole("img", { name: "Live camera" })).toBeVisible();
  await expect(page.getByRole("img", { name: "Live camera" })).toHaveCount(1);
  const original = await viewer.boundingBox();
  if (!original) throw new Error("Floating camera has no geometry");
  await viewer.getByRole("button", { name: "Move floating camera" }).press("ArrowLeft");
  await expect.poll(async () => (await viewer.boundingBox())?.x ?? Infinity).toBeLessThan(original.x);
  await viewer.getByRole("button", { name: "Resize floating camera" }).press("ArrowLeft");
  const resized = await viewer.boundingBox();
  expect(resized?.width).toBeLessThan(original.width);
  expect((resized?.width ?? 0) / (resized?.height ?? 1)).toBeCloseTo(16 / 9, 2);

  await lab.getByRole("button", { name: "Float camera, Lab" }).click();
  await expect(viewer).toBeHidden();
  await expect(atlas.getByRole("img", { name: "Snapshot from Atlas" })).toBeVisible();
  const nextViewer = page.getByRole("region", { name: "Lab camera", exact: true });
  const rotated = nextViewer.getByRole("img", { name: "Live camera" });
  await expect(rotated).toHaveCSS("transform", "matrix(0, 1, -1, 0, 0, 0)");
  const replaced = await nextViewer.boundingBox();
  expect(replaced).toEqual(original);
  const picture = await rotated.boundingBox();
  expect(picture?.height).toBeCloseTo(original.height, 1);
  expect(picture?.width).toBeCloseTo(original.width, 1);
  await nextViewer.getByRole("button", { name: "Close" }).click();
  await expect(atlas.getByRole("img", { name: "Live camera" })).toBeVisible();
  await expect(lab.getByRole("img", { name: "Snapshot from Lab" })).toBeVisible();
  await expect(lab.getByRole("button", { name: "Float camera, Lab" })).toBeFocused();

  await lab.getByRole("button", { name: "Float camera, Lab" }).click();
  await page.getByRole("textbox", { name: "Find a printer" }).fill("Atlas");
  await expect(lab).toHaveCount(0);
  await nextViewer.getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("button", { name: "Cameras", exact: true })).toBeFocused();
  expect(commands).toEqual([]);
});

test("phone Cameras has no Float and reopens the row with keyboard focus intact", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await useCameraFleet(page);
  const atlas = cameraCard(page, "Atlas");
  await expect(atlas.getByRole("button", { name: "Full screen, Atlas" })).toBeVisible();
  await expect(page.getByRole("button", { name: /Float camera/ })).toHaveCount(0);
  const collapse = atlas.getByRole("button", { name: "Collapse camera, Atlas" });
  await expect(collapse).toHaveCSS("min-height", "44px");
  await collapse.press("Enter");
  const reopen = atlas.getByRole("button", { name: "Open camera, Atlas" });
  await expect(reopen).toBeFocused();
  await expect(atlas.getByRole("img", { name: "Live camera" })).toHaveCount(0);
  await reopen.press("Space");
  await expect(collapse).toBeFocused();
  await atlas.getByRole("button", { name: "Show full card, Atlas" }).press("Enter");
  await expect(atlas.getByRole("heading", { name: "Temperatures" })).toBeVisible();
  await expect(atlas.getByRole("button", { name: "Return to camera, Atlas" })).toBeFocused();
  await expect(atlas.getByRole("button", { name: "Full screen", exact: true })).toBeVisible();
  await expect(atlas.getByRole("button", { name: "Float the camera", exact: true })).toHaveCount(0);
});

test("the next camera row repacks when a tile becomes a full card", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await useCameraFleet(page);
  const atlas = cameraCard(page, "Atlas");
  const lab = cameraCard(page, "Lab");
  const core = cameraCard(page, "Core One");
  await expect(atlas.getByRole("img", { name: "Live camera" })).toBeVisible();
  await expect(lab.getByRole("img", { name: "Snapshot from Lab" })).toBeVisible();
  const upper = await atlas.boundingBox();
  const lower = await core.boundingBox();
  expect(upper?.x).toBe(lower?.x);

  await atlas.getByRole("button", { name: "Show full card, Atlas" }).click();
  await expect(atlas.getByRole("heading", { name: "Temperatures" })).toBeVisible();
  await expect.poll(async () => (await core.boundingBox())?.x).toBe((await lab.boundingBox())?.x);
});

test("starting a paused camera on a phone keeps it in full screen", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await useCameraFleet(page, "paused");
  const atlas = cameraCard(page, "Atlas");
  await atlas.getByRole("button", { name: "Full screen, Atlas" }).click();
  const exit = atlas.getByRole("button", { name: "Exit full screen, Atlas" });
  await expect(exit).toBeVisible();
  await atlas.getByRole("button", { name: "Play camera, Atlas" }).click();
  await expect(exit).toBeVisible();
  await expect(atlas.getByRole("img", { name: "Live camera" })).toBeVisible();
  await exit.click();
  await expect(atlas.getByRole("button", { name: "Full screen, Atlas" })).toBeVisible();
});

function cameraCard(page: Page, name: string) {
  return page.getByRole("article").filter({ has: page.getByRole("heading", { name, exact: true }) });
}
