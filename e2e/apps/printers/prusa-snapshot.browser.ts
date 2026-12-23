import { expect, type Page, test } from "@playwright/test";
import { printerFixture, prusaCoreOneL } from "../../printer-fixture";
import { required } from "../../required";
import { openWorkshop } from "./workshop-fixture";

const base = "/api/printers/prusa-connect";
const target = {
  id: "767c2385-2d16-4eb2-ab82-16cde40d4926",
  account_id: "e3531c31-d60c-4511-9a20-e00459ec9a97",
  revision: "31255b1d-385f-4989-b7da-8c399f2dcef2",
};
const labels = { name: "Personal Core", location: null };
const now = Date.parse("2026-12-20T12:00:00Z");
const local = printerFixture({
  id: "2d39d32b-8467-4ce7-a226-28c3fdd033b1",
  connection_revision: "f944c13e-8cda-4a05-8f37-462de50d6bd8",
  name: "Workshop Core",
  model: prusaCoreOneL,
  status: "connected",
  job_state: "standby",
});

async function setup(page: Page, camera?: "buddy" | "prusalink") {
  await page.clock.setFixedTime(now);
  const linked = camera !== undefined;
  const printer = {
    ...target,
    ...labels,
    connection: "Studio account",
    model: "COREONEL",
    online: true,
    state: "IDLE",
    checked_at: new Date(now).toISOString(),
    can_manage_camera: linked,
    cloud_snapshots: true,
    ...(linked && { local_id: local.id, local_revision: local.connection_revision }),
    ...(camera === "buddy" && {
      camera: { kind: "rtsp", id: "82ba68df-0ced-4a6d-a172-f2159bc68cc2", shown: "rtsp://192.168.1.72/live" },
    }),
  };
  // Use Chromium's own JPEG encoder; the fixture contains no real camera data.
  const jpeg = await page.evaluate(() => {
    const canvas = document.createElement("canvas");
    canvas.width = 160;
    canvas.height = 90;
    return canvas.toDataURL("image/jpeg").split(",")[1];
  });
  let requests = 0;
  const shared =
    camera === "prusalink"
      ? printerFixture({ ...local, camera: { kind: "mjpeg", shown: "http://camera.local/stream" } })
      : local;
  await page.route("**/api/printers", (route) => route.fulfill({ json: linked ? [shared] : [] }));
  await page.route("**/api/printers/events", (route) => route.abort());
  await page.route("**/api/printers/{display-preference,camera-preferences}", (route) =>
    route.fulfill({ status: 404 }),
  );
  await page.route(`**${base}`, (route) => route.fulfill({ json: { printers: [printer] } }));
  await page.route(`**${base}/poll`, (route) => route.fulfill({ status: 204 }));
  await page.route(`**${base}/edit`, (route) => {
    expect(route.request().postDataJSON()).toEqual({ ...target, ...labels, cloud_snapshots: false });
    printer.cloud_snapshots = false;
    return route.fulfill({ status: 204 });
  });
  await page.route(`**${base}/snapshot`, (route) => {
    expect(route.request().method()).toBe("POST");
    expect(route.request().postDataJSON()).toEqual(target);
    requests++;
    if (requests === 2) return route.fulfill({ status: 502 });
    const age = requests === 1 ? 720 : 4;
    return route.fulfill({
      contentType: "image/jpeg",
      body: Buffer.from(required(jpeg, "an encoded JPEG"), "base64"),
      headers: {
        "Cache-Control": "no-store",
        "X-Prusa-Age-Seconds": String(age),
        "X-Prusa-Captured-At": new Date(now - age * 1000).toISOString(),
      },
    });
  });
  await openWorkshop(page);
  return () => requests;
}

for (const width of [390, 1356]) {
  test(`a configured PrusaLink feed replaces the Connect still at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.route(`**/api/printers/${local.id}/camera/mjpeg`, (route) =>
      route.fulfill({
        contentType: "image/svg+xml",
        body: '<svg xmlns="http://www.w3.org/2000/svg" width="160" height="90"/>',
      }),
    );
    const requests = await setup(page, "prusalink");
    const card = page.getByRole("article", { name: local.name });
    await expect(card.getByRole("button", { name: /PrusaLink \+ Prusa Connect/ })).toBeVisible();
    await expect(card.getByText("Private · Prusa Connect")).toHaveCount(0);
    await card.getByRole("button", { name: `Camera on ${local.name}` }).click();
    await expect(card.getByRole("img", { name: "Live camera" })).toBeVisible();
    await expect(card.getByRole("button", { name: /(?:View|Refresh|Retry) snapshot/ })).toHaveCount(0);
    await expect(card.getByRole("img", { name: "Prusa Connect snapshot" })).toHaveCount(0);
    expect(requests()).toBe(0);
  });

  test(`a linked printer keeps private photos separate from live video at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    const requests = await setup(page, "buddy");
    const card = page.getByRole("article", { name: local.name });
    const live = card.getByRole("button", { name: `Camera on ${local.name}` });
    await expect(live).toBeVisible();
    expect(requests()).toBe(0);
    await card.getByRole("button", { name: "View snapshot" }).click();
    const photo = card.getByRole("img", { name: "Prusa Connect snapshot" });
    await expect(photo).toBeVisible();
    await expect(live).toHaveAttribute("aria-pressed", "false");
    await card.getByRole("button", { name: `Actions for ${local.name}` }).click();
    await page.getByRole("button", { name: "Manage Prusa Connect" }).click();
    const edit = page.getByRole("dialog", { name: "Manage Prusa Connect" });
    await edit.getByRole("checkbox", { name: "Prusa Connect snapshots" }).uncheck();
    await edit.getByRole("button", { name: "Save changes" }).click();
    await expect(edit).toBeHidden();
    await expect(photo).toHaveCount(0);
    await expect(live).toBeVisible();
    expect(requests()).toBe(1);
  });

  test(`private Connect snapshot, retry and opt-out at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    const requests = await setup(page);
    const card = page.getByRole("article", { name: labels.name });
    const show = card.getByRole("button", { name: "View snapshot" });
    const photo = card.getByRole("img", { name: "Prusa Connect snapshot" });
    await expect(show).toBeVisible();
    expect(requests()).toBe(0);
    await show.click();
    await expect(photo).toBeVisible();
    await expect.poll(() => photo.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(160);
    await expect(card.getByText(/Stale/)).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await card.getByRole("button", { name: "Refresh snapshot" }).click();
    await expect(card.getByText(/Snapshot unavailable/)).toBeVisible();
    expect(requests()).toBe(2);
    await card.getByRole("button", { name: "Retry snapshot" }).click();
    await expect(photo).toBeVisible();
    await expect(card.getByText(/Stale/)).toHaveCount(0);
    await card.getByRole("button", { name: "Close snapshot" }).click();
    await expect(photo).toHaveCount(0);
    await card.getByRole("button", { name: `Actions for ${labels.name}` }).click();
    await page.getByRole("button", { name: "Edit printer" }).click();
    const edit = page.getByRole("dialog", { name: "Edit printer" });
    await edit.getByRole("checkbox", { name: "Prusa Connect snapshots" }).uncheck();
    await edit.getByRole("button", { name: "Save changes" }).click();
    await expect(edit).toBeHidden();
    await expect(show).toHaveCount(0);
    expect(requests()).toBe(3);
  });
}
