import { expect, type Page, test } from "@playwright/test";
import { openWorkshop } from "./workshop-fixture";

const base = "/api/printers/prusa-connect";
const target = {
  id: "1e01e410-f700-4c63-8a96-bbdcc50dbf6c",
  account_id: "57153f6d-7390-4119-b369-69a1d44293ce",
  revision: "7552f3fd-0631-40fe-be37-401a65932182",
};
const labels = { name: "Studio XL", location: "Workshop" };
const ip = "192.168.1.72";
const camera = { kind: "rtsp", shown: `rtsp://${ip}/live`, id: "3bc26199-11bf-4083-8da8-30fb043084b6" };

async function privateFleet(page: Page) {
  const printer = {
    ...target,
    ...labels,
    connection: "Studio account",
    model: "Prusa XL",
    online: false,
    state: null,
    checked_at: "2025-01-01T12:00:00Z",
    can_manage_camera: true,
  };
  const unexpected: string[] = [];
  const streams: string[] = [];
  const closed: string[] = [];
  let saved = false;
  await page.route(
    (url) => url.hostname === ip || url.pathname.startsWith("/api/printers/"),
    (route) => {
      unexpected.push(`${route.request().method()} ${route.request().url()}`);
      return route.abort();
    },
  );
  await page.route("**/api/printers", (route) => route.fulfill({ json: [] }));
  await page.route("**/api/printers/events", (route) => route.abort());
  await page.route("**/api/printers/display-preference", (route) => route.fulfill({ status: 404 }));
  await page.route("**/api/printers/camera-preferences", (route) =>
    route.fulfill({
      json: {
        profile_scope: "a6bb5725-c8b1-4f79-9344-af08950175f9",
        live_feeds: "paused",
        max_live_feeds: 1,
        snapshot_interval_seconds: 10,
        show_without_camera: false,
      },
    }),
  );
  await page.route(`**${base}`, (route) =>
    route.fulfill({ json: { printers: [{ ...printer, camera: saved ? camera : null }] } }),
  );
  await page.route(`**${base}/poll`, (route) => route.fulfill({ status: 204 }));
  await page.route(`**${base}/edit`, (route) => {
    expect(route.request().method()).toBe("POST");
    expect(route.request().postDataJSON()).toEqual({ ...target, ...labels, buddy_camera: ip });
    saved = true;
    return route.fulfill({ status: 204 });
  });
  await page.routeWebSocket(
    (url) => url.hostname === ip || url.pathname.includes("/camera/"),
    (socket) => {
      streams.push(socket.url());
      socket.onClose(() => closed.push(socket.url()));
    },
  );
  await openWorkshop(page);
  return { streams, closed, unexpected };
}

test("a saved Buddy3D plays on demand even when the last Prusa Connect check was offline", async ({ page }) => {
  const { streams, closed, unexpected } = await privateFleet(page);
  const card = page.getByRole("article", { name: labels.name });
  await expect(card.getByText("Offline", { exact: true })).toBeVisible();
  await card.getByRole("button", { name: `Actions for ${labels.name}` }).click();
  await page.getByRole("button", { name: "Edit printer" }).click();
  const edit = page.getByRole("dialog", { name: "Edit printer" });
  await edit.getByRole("textbox", { name: /Buddy3D camera IP/i }).fill(ip);
  await edit.getByRole("button", { name: "Save changes" }).click();
  await expect(edit).toBeHidden();
  await expect(card.getByRole("button", { name: `Camera on ${labels.name}` })).toBeVisible();

  await page.getByRole("button", { name: "Cameras", exact: true }).click();
  const play = page.getByRole("button", { name: `Play camera, ${labels.name}` });
  await expect(play).toBeVisible();
  expect(streams).toEqual([]);
  await play.press("Enter");
  const stream = new URL(`${base}/${target.id}/camera/${camera.id}/stream`, page.url());
  stream.protocol = stream.protocol === "https:" ? "wss:" : "ws:";
  await expect.poll(() => streams).toEqual([stream.href]);
  expect(closed).toEqual([]);
  await expect(page.getByRole("button", { name: /light|pause print|resume print|stop print/i })).toHaveCount(0);
  await page.getByRole("button", { name: `Collapse camera, ${labels.name}` }).click();
  await expect(page.getByRole("button", { name: `Open camera, ${labels.name}` })).toBeVisible();
  await expect.poll(() => closed).toEqual([stream.href]);
  expect(unexpected).toEqual([]);
});
