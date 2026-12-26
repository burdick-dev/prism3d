import { expect, type Page, test } from "@playwright/test";
import type { Camera } from "../../../apps/printers/web/src/fleet-data/camera";
import type { PrinterError } from "../../../apps/printers/web/src/fleet-data/errors";
import { card, printer, workshopApi } from "./workshop-fixture";

const frame =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 90"><rect width="160" height="90" fill="#655851"/><rect x="28" y="24" width="104" height="42" fill="#e1944d"/></svg>';
const camera: Camera = { kind: "mjpeg", shown: "http://printer.invalid/camera" };
const warning: PrinterError = {
  message: "fixture.notice",
  category: "camera",
  level: "check",
  place: "camera",
  title: "Camera notice",
  detail: "Check the camera",
};

for (const width of [1280, 390]) {
  test(`camera notices keep a contrasting label on the danger fill across themes at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    const atlas = printer("atlas", "Atlas", { camera, errors: [warning] });
    await workshopApi(page, () => [atlas], { layout: "cameras", liveFeeds: "paused" });
    await page.goto("/");
    const notice = page.getByRole("button", { name: "1 notice, Atlas" });
    await expect(notice).toBeVisible();
    // On phones the pill is painted inside a larger, transparent tap target.
    const pill = width === 390 ? ({ pseudo: "before" } as const) : {};
    await expect(notice).toHaveCSS("color", "rgb(255, 255, 255)");
    await expect(notice).toHaveCSS("background-color", "rgb(180, 35, 24)", pill);
    await page.emulateMedia({ colorScheme: "dark" });
    await expect(notice).toHaveCSS("color", "rgb(31, 36, 44)");
    await expect(notice).toHaveCSS("background-color", "rgb(242, 128, 122)", pill);
  });
}

async function openCameras(page: Page, liveFeeds: "limited" | "paused" = "limited", rotateLab = false) {
  const fleet = [
    printer("atlas", "Atlas", {
      camera,
      job_state: "printing",
      job_progress: 0.62,
      job_name: "bracket.3mf",
      light_on: false,
      errors: [warning],
    }),
    printer("lab", "Lab", {
      camera,
      ...(rotateLab && { camera_rotation: 90 }),
      job_state: "printing",
      job_progress: 0.41,
    }),
    printer("core", "Core One", { camera: null }),
  ];
  await workshopApi(page, () => fleet, { liveFeeds });
  await page.route("**/api/printers/*/camera/{mjpeg,snapshot}", (route) =>
    route.fulfill({ contentType: "image/svg+xml", body: frame }),
  );
  await page.goto("/");
  await page.getByRole("button", { name: "Cameras", exact: true }).click();
}

test("the fleet toolbar fits the phone at normal and enlarged text sizes in every view", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openCameras(page);
  const views = page.getByRole("group", { name: "Fleet view" });
  const search = page.getByRole("textbox", { name: "Find a printer" });
  const group = page.getByRole("combobox", { name: "Group by" });
  for (const rootSize of [16, 24]) {
    await page.evaluate(async (pixels) => {
      document.documentElement.style.fontSize = `${pixels}px`;
      await document.fonts.ready;
    }, rootSize);
    await search.focus();
    await expect(search).toBeInViewport({ ratio: 1 });
    for (const name of ["Cards", "Compact", "Cameras"]) {
      const button = views.getByRole("button", { name, exact: true });
      await page.keyboard.press("Tab");
      await expect(button).toBeFocused();
      await page.keyboard.press("Enter");
      await expect(button).toHaveAttribute("aria-pressed", "true");
      await expect(button).toBeFocused();
      await expect(views).toBeInViewport({ ratio: 1 });
      expect(await button.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    }
    await page.keyboard.press("Tab");
    await expect(group).toBeFocused();
    await expect(group).toBeInViewport({ ratio: 1 });
  }
});

for (const width of [390, 1280]) {
  test(`enlarged camera labels stay clear of the controls at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await openCameras(page);
    const atlas = card(page, "Atlas");
    const firstControl = atlas.getByRole("button", { name: /^(Full screen|Float camera), Atlas$/ });
    await expect(firstControl).toBeVisible();
    await page.evaluate(async () => {
      document.documentElement.style.fontSize = "24px";
      await document.fonts.ready;
    });
    const name = atlas.getByRole("heading", { name: "Atlas" });
    const state = atlas.getByText("Printing", { exact: true });
    // Body strong and Secondary at 150% text size.
    await expect(name).toHaveCSS("font-size", "21px");
    await expect(state).toHaveCSS("font-size", "18px");
    expect(await name.evaluate((node) => node.scrollWidth - node.clientWidth)).toBe(0);
    const statusEnd = await state.evaluate((node) => node.getBoundingClientRect().right);
    expect(statusEnd).toBeLessThan(await firstControl.evaluate((node) => node.getBoundingClientRect().left));
    const notice = atlas.getByRole("button", { name: "1 notice, Atlas" });
    const progress = atlas.getByText("62%", { exact: true });
    const noticeBottom = await notice.evaluate((node) => node.getBoundingClientRect().bottom);
    expect(noticeBottom).toBeLessThanOrEqual(await progress.evaluate((node) => node.getBoundingClientRect().top));
    await expect(atlas.getByTitle("bracket.3mf")).toBeVisible();
  });
}

test("a floating feed uses the live budget and its replacement resets geometry and docks in display order", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const commands: string[] = [];
  page.on("request", (request) => {
    const { pathname } = new URL(request.url());
    if (request.method() === "POST" && pathname.startsWith("/api/printers/") && pathname.endsWith("/controls"))
      commands.push(pathname);
  });
  await openCameras(page, "limited", true);
  const atlas = card(page, "Atlas");
  const lab = card(page, "Lab");
  const labSnapshot = lab.getByRole("img", { name: "Snapshot from Lab" });
  const atlasFeed = atlas.getByRole("img", { name: "Live camera" });
  await expect(labSnapshot).toBeVisible();
  await expect(labSnapshot).toHaveCSS("transform", "matrix(0, 1, -1, 0, 0, 0)");
  await expect(atlasFeed).toBeVisible();
  await atlas.getByRole("button", { name: "Float camera, Atlas" }).click();
  await expect(atlasFeed).toHaveCount(0);
  await expect(atlas.getByRole("status").and(atlas.locator('[data-state="floating"]'))).toBeVisible();
  const viewer = page.getByRole("region", { name: "Atlas camera", exact: true });
  await expect(viewer.getByRole("img", { name: "Live camera" })).toBeVisible();
  await expect(page.getByRole("img", { name: "Live camera" })).toHaveCount(1);
  const original = await viewer.boundingBox();
  if (!original) throw new Error("Floating camera is not laid out");
  await viewer.getByRole("button", { name: "Move floating camera" }).press("ArrowLeft");
  await expect.poll(async () => (await viewer.boundingBox())?.x).toBeLessThan(original.x);
  await viewer.getByRole("button", { name: "Resize floating camera" }).press("ArrowLeft");
  const resized = await viewer.boundingBox();
  if (!resized) throw new Error("Floating camera is not laid out after resizing");
  expect(resized.width).toBeLessThan(original.width);
  expect(resized.width / resized.height).toBeCloseTo(16 / 9, 2);

  const floatLab = lab.getByRole("button", { name: "Float camera, Lab" });
  await floatLab.click();
  await expect(viewer).toBeHidden();
  await expect(atlas.getByRole("img", { name: "Snapshot from Atlas" })).toBeVisible();
  const nextViewer = page.getByRole("region", { name: "Lab camera", exact: true });
  const rotated = nextViewer.getByRole("img", { name: "Live camera" });
  await expect(rotated).toHaveCSS("transform", "matrix(0, 1, -1, 0, 0, 0)");
  expect(await nextViewer.boundingBox()).toEqual(original);
  const picture = await rotated.boundingBox();
  expect(picture?.height).toBeCloseTo(original.height, 1);
  expect(picture?.width).toBeCloseTo(original.width, 1);
  await nextViewer.getByRole("button", { name: "Close" }).click();
  await expect(atlasFeed).toBeVisible();
  await expect(labSnapshot).toBeVisible();
  await expect(floatLab).toBeFocused();

  await floatLab.click();
  await page.getByRole("textbox", { name: "Find a printer" }).fill("Atlas");
  await expect(lab).toHaveCount(0);
  await nextViewer.getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("button", { name: "Cameras", exact: true })).toBeFocused();
  expect(commands).toEqual([]);
});

test("a budget-limited snapshot shows its age since the last successful frame", async ({ page }) => {
  await page.clock.install({ time: new Date("2026-01-01T12:00:00Z") });
  await page.clock.pauseAt(new Date("2026-01-01T12:01:00Z"));
  await openCameras(page);
  const snapshot = card(page, "Lab").getByRole("figure", { name: "Camera snapshot, Lab" });
  await expect(snapshot.getByRole("img", { name: "Snapshot from Lab" })).toBeVisible();
  // The figure's only text is its age caption. Parse the number, not the label.
  const age = async () => Number.parseInt((await snapshot.textContent())?.match(/\d+/)?.[0] ?? "", 10);
  expect(await age()).toBe(0);
  await page.clock.runFor(2000);
  await expect.poll(age).toBe(2);
});

test("the next camera row repacks when a tile becomes a full card", async ({ page }) => {
  // Supply two tile columns without needing the release sidebar to take up space.
  await page.setViewportSize({ width: 1010, height: 900 });
  await openCameras(page);
  const atlas = card(page, "Atlas");
  const lab = card(page, "Lab");
  const core = card(page, "Core One");
  await expect(atlas.getByRole("img", { name: "Live camera" })).toBeVisible();
  await expect(lab.getByRole("img", { name: "Snapshot from Lab" })).toBeVisible();
  await expect(core).toBeVisible();
  const upper = await atlas.boundingBox();
  expect((await core.boundingBox())?.x).toBe(upper?.x);

  await atlas.getByRole("button", { name: "Show full card, Atlas" }).click();
  await expect(atlas.getByRole("heading", { name: "Temperatures" })).toBeVisible();
  await expect.poll(async () => (await core.boundingBox())?.x).toBe((await lab.boundingBox())?.x);
});

test.describe("phone Cameras", () => {
  test.use({ viewport: { width: 390, height: 844 } });

  test("collapse, reopen and full-card controls keep keyboard focus in the tile", async ({ page }) => {
    await openCameras(page);
    const atlas = card(page, "Atlas");
    await expect(atlas.getByRole("button", { name: "Full screen, Atlas" })).toBeVisible();
    await expect(page.getByRole("button", { name: /^Float camera,/ })).toHaveCount(0);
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

  test("playing a paused feed does not exit full screen", async ({ page }) => {
    await openCameras(page, "paused");
    const atlas = card(page, "Atlas");
    await atlas.getByRole("button", { name: "Full screen, Atlas" }).click();
    const exit = atlas.getByRole("button", { name: "Exit full screen, Atlas" });
    await expect(exit).toBeVisible();
    await atlas.getByRole("button", { name: "Play camera, Atlas" }).click();
    await expect(exit).toBeVisible();
    await expect(atlas.getByRole("img", { name: "Live camera" })).toBeVisible();
    await exit.click();
    await expect(atlas.getByRole("button", { name: "Full screen, Atlas" })).toBeVisible();
  });
});
