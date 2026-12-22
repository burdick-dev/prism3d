import { afterEach, expect, jest, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, render, screen, waitFor, within } from "../../__tests__/as-admin";
import { nth } from "../../__tests__/items";
import { CameraSnapshot } from "../cameras/camera-snapshot";
import { successfulPrinterList } from "../data/query";
import { WorkshopScreen } from "../screen";
import { printer } from "./fixtures";
import { workshop } from "./workshop-api";

const path = "/api/printers/prusa-connect";
const target = {
  id: "83635522-2c25-47fc-b3ef-142b68917c41",
  account_id: "85e5cf44-1b92-4bfb-80e0-ea1acaa189ae",
  revision: "c1a4daac-f70d-40b6-b8f3-f18b9af16400",
};
const labels = { name: "Studio Core", location: "Loft" };
const ip = "192.168.1.72";
const camera = { kind: "rtsp", shown: `rtsp://${ip}/live`, id: "537b2d29-2506-4600-9269-07a457de9be4" };
const media = `${path}/${target.id}/camera/${camera.id}`;
const core = {
  ...target,
  ...labels,
  model: "Prusa CORE One",
  connection: "Studio account",
  state: null,
  online: false,
  checked_at: "2025-01-01T12:00:00Z",
  can_manage_camera: true,
  camera,
};
const cameraButton = `Camera on ${core.name}`;
const field = /Buddy3D camera IP/i;

async function edit(saved: typeof camera | null, canManage = true) {
  const api = workshop([]);
  api.route(`GET ${path}`, { body: { printers: [{ ...core, camera: saved, can_manage_camera: canManage }] } });
  api.route(`POST ${path}/edit`, { status: 204 });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("button", { name: `Actions for ${core.name}` }));
  await user.click(screen.getByRole("button", { name: "Edit printer" }));
  const dialog = within(screen.getByRole("dialog", { name: "Edit printer" }));
  const save = dialog.getByRole("button", { name: "Save changes" });
  return { api, user, dialog, save };
}

test("a private Buddy3D IP can be added without changing the printer labels", async () => {
  const { api, user, dialog, save } = await edit(null);
  const input = dialog.getByRole<HTMLInputElement>("textbox", { name: field });
  expect(input.required).toBe(false);
  for (const invalid of [
    "203.0.113.12",
    "camera.example",
    "192.168.1.300",
    `rtsp://${ip}:8554/live`,
    `rtsp://viewer:example@${ip}/live`,
  ]) {
    await user.type(input, invalid);
    await user.click(save);
    expect(api.sent("POST", `${path}/edit`)).toEqual([]);
    await user.clear(input);
  }
  await user.type(input, ip);
  api.route(`GET ${path}`, { body: { printers: [core] } });
  await user.click(save);
  expect(await screen.findByRole("button", { name: cameraButton })).toBeTruthy();
  expect(nth(api.sent("POST", `${path}/edit`), 0).body).toEqual({ ...target, ...labels, buddy_camera: ip });
});

test("pasting a standard Buddy3D URL saves only the camera IP", async () => {
  const { api, user, dialog, save } = await edit(camera);
  await user.click(dialog.getByRole("button", { name: "Forget camera" }));
  await user.click(dialog.getByRole("button", { name: "Keep camera" }));
  const input = dialog.getByRole<HTMLInputElement>("textbox", { name: field });
  expect(input.placeholder).toBe(ip);
  await user.type(input, "rtsp://172.16.0.8:554/live");
  await user.click(save);
  expect(nth(api.sent("POST", `${path}/edit`), 0).body).toEqual({ ...target, ...labels, buddy_camera: "172.16.0.8" });
});

test("editing labels leaves the saved Buddy3D alone", async () => {
  const { api, user, dialog, save } = await edit(camera);
  expect(dialog.getByRole("textbox", { name: field })).toBeTruthy();
  const location = dialog.getByRole("textbox", { name: "Location" });
  await user.clear(location);
  await user.type(location, "Loft B");
  await user.click(save);
  expect(nth(api.sent("POST", `${path}/edit`), 0).body).toEqual({ ...target, ...labels, location: "Loft B" });
});

test("Forget camera removes the private camera only when the edit is saved", async () => {
  const { api, user, dialog, save } = await edit(camera);
  await user.click(dialog.getByRole("button", { name: "Forget camera" }));
  expect(api.sent("POST", `${path}/edit`)).toEqual([]);
  api.route(`GET ${path}`, { body: { printers: [{ ...core, camera: null }] } });
  await user.click(save);
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(nth(api.sent("POST", `${path}/edit`), 0).body).toEqual({ ...target, ...labels, buddy_camera: null });
  expect(screen.getByRole("article", { name: core.name })).toBeTruthy();
  expect(screen.queryByRole("button", { name: cameraButton })).toBeNull();
});

test("a non-admin can edit the printer labels but cannot configure or forget its camera", async () => {
  const { dialog } = await edit(null, false);
  expect(dialog.getByRole("textbox", { name: "Name" })).toBeTruthy();
  expect(dialog.getByRole("textbox", { name: "Location" })).toBeTruthy();
  expect(dialog.queryByRole("textbox", { name: field })).toBeNull();
  expect(dialog.queryByRole("button", { name: "Forget camera" })).toBeNull();
});

// Like camera.test.tsx, stop at the socket handshake: no codec, video or camera connection.
const scope = globalThis as unknown as Record<string, unknown>;
const browser = { WebSocket: scope["WebSocket"], MediaSource: scope["MediaSource"] };
afterEach(() => {
  Object.assign(scope, browser);
});

function watch(shared: ReturnType<typeof printer>[]) {
  const sockets: { url: string; closed: boolean }[] = [];
  scope["MediaSource"] = class {};
  scope["WebSocket"] = class {
    closed = false;
    constructor(readonly url: string) {
      sockets.push(this);
    }
    close() {
      this.closed = true;
    }
  };
  const api = workshop(shared);
  api.route(`GET ${path}`, { body: { printers: [core] } });
  render(<WorkshopScreen />);
  return { api, sockets, user: userEvent.setup() };
}

test("an offline Prusa check does not block Buddy3D; hiding the feed or page closes the private stream", async () => {
  const { api, sockets, user } = watch([]);
  const button = await screen.findByRole("button", { name: cameraButton });
  expect(within(screen.getByRole("article", { name: core.name })).getByText("Offline")).toBeTruthy();
  expect(sockets).toEqual([]);
  await user.click(button);
  expect(sockets.map((socket) => socket.url)).toEqual([`ws://localhost${media}/stream`]);
  expect(nth(sockets, 0).closed).toBe(false);
  expect(screen.queryByRole("button", { name: /light|pause|resume|stop/i })).toBeNull();
  await user.click(button);
  expect(nth(sockets, 0).closed).toBe(true);
  await user.click(button);
  expect(nth(sockets, 1).closed).toBe(false);
  await act(async () => window.dispatchEvent(new Event("pagehide")));
  expect(nth(sockets, 1).closed).toBe(true);
  expect(screen.queryByRole("article", { name: core.name })).toBeNull();
  expect(api.sent("POST", `/api/printers/${target.id}/controls`)).toEqual([]);
  expect(api.sent("POST", `${path}/refresh`)).toEqual([]);
});

test("a refused private snapshot discards the previous picture immediately", async () => {
  jest.useFakeTimers();
  try {
    const api = workshop([]);
    api.route(`GET ${media}/snapshot`, { body: "frame" });
    const buddy = { printerId: target.id, cameraId: camera.id };
    const { unmount } = render(<CameraSnapshot printerId="private" name={core.name} interval={5} buddy={buddy} />);
    await act(async () => {});
    expect(screen.getByRole("img", { name: `Snapshot from ${core.name}` })).toBeTruthy();
    api.route(`GET ${media}/snapshot`, { status: 403 });
    await act(async () => jest.advanceTimersByTime(5000));
    expect(screen.queryByRole("img")).toBeNull();
    expect(screen.getByText("Snapshot unavailable")).toBeTruthy();
    unmount();
  } finally {
    jest.useRealTimers();
  }
});

test("Cameras keeps Buddy3D when hiding empty rows, shares the live limit and stops on lost access", async () => {
  const atlas = printer({ name: "Atlas", light_on: false, camera: { kind: "mjpeg", shown: "http://atlas.example" } });
  const shared = [atlas, printer({ id: "2", name: "Lab", camera: null })];
  const { api, sockets, user } = watch(shared);
  api.route("GET /api/printers/camera-preferences", {
    body: {
      profile_scope: "5747639e-7596-4ea3-9403-c6fe6d71286c",
      live_feeds: "limited",
      max_live_feeds: 1,
      snapshot_interval_seconds: 10,
      show_without_camera: false,
    },
  });
  api.route(`GET ${media}/snapshot`, { body: "frame" });
  await screen.findByRole("button", { name: cameraButton });
  await user.click(screen.getByRole("button", { name: "Cameras" }));
  const still = await screen.findByRole("img", { name: `Snapshot from ${core.name}` });
  expect(screen.getByText(/1 without a camera hidden/)).toBeTruthy();
  expect(screen.queryByRole("heading", { name: "Lab" })).toBeNull();
  expect(screen.getByRole("img", { name: "Live camera" })).toBeTruthy();
  expect(sockets).toEqual([]);
  expect(api.sent("GET", `/api/printers/${target.id}/camera/snapshot`)).toEqual([]);
  expect(successfulPrinterList()).toEqual(shared);

  await user.click(screen.getByRole("button", { name: "Collapse camera, Atlas" }));
  expect(still.isConnected).toBe(false);
  expect(sockets.map((socket) => socket.url)).toEqual([`ws://localhost${media}/stream`]);
  expect(nth(sockets, 0).closed).toBe(false);
  api.route(`GET ${path}`, { status: 401 });
  await act(async () => window.dispatchEvent(new Event("focus")));
  expect(nth(sockets, 0).closed).toBe(true);
  expect(screen.queryByText(core.name)).toBeNull();
  expect(screen.getByRole("heading", { name: "Atlas" })).toBeTruthy();
  expect(api.sent("POST", `/api/printers/${atlas.id}/controls`)).toEqual([]);
  expect(api.sent("POST", `/api/printers/${target.id}/controls`)).toEqual([]);
});
