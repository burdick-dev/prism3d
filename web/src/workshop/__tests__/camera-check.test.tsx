import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, render, screen } from "../../__tests__/as-admin";
import { nth } from "../../__tests__/items";
import { WorkshopScreen } from "../screen";
import { add, button, devicesPath, edit, editPath, source, still } from "./camera-form";
import { coreOneModel, printer, u1Model, x1cModel } from "./fixtures";
import { workshop } from "./workshop-api";

const path = "/api/printers/camera/test";
const route = `POST ${path}`;
const frame = { kind: "mjpeg", width: 640, height: 360, bytes: 20480, elapsed_ms: 42 };
const camera = { kind: "mjpeg", shown: "https://camera.example" } as const;
const snapshot = "https://still.example";
const camera_config = { custom: true, kind: "mjpeg", snapshot } as const;
const primary = () => screen.getByRole<HTMLInputElement>("textbox", { name: /Camera URL/ });
const format = () => screen.getByRole("combobox", { name: "Camera format" });
const noTest = (name = "Test camera") => expect(screen.queryByRole("button", { name })).toBeNull();

test("Add tests only the chosen URL and format, never the printer or the other address", async () => {
  const { api, user } = await add(u1Model);
  api.route(route, { body: frame });
  noTest();
  await user.click(source("Custom URL"));
  noTest();
  noTest("Test snapshot");
  const url = `${camera.shown}/video?key=${crypto.randomUUID()}`;
  await user.type(primary(), url);
  await user.selectOptions(format(), "mjpeg");
  await user.type(still(), `${snapshot}/image`);
  expect(api.sent("POST", path)).toEqual([]);
  await user.click(button("Test camera"));
  const status = await screen.findByText(/640 × 360/);
  expect(status.textContent).toBe("MJPEG frame received · 640 × 360 · 20 KiB JPEG · 42 ms");
  expect(status.textContent).not.toContain(url);
  expect(api.sent("POST", path)[0]).toMatchObject({ query: "" });
  expect(nth(api.sent("POST", path), 0).body).toEqual({ source: "url", camera: url, camera_kind: "mjpeg" });
  await user.type(primary(), "2");
  expect(screen.queryByText(/640 × 360/)).toBeNull();
  await user.click(button("Test snapshot"));
  expect(nth(api.sent("POST", path), 1).body).toEqual({
    source: "url",
    camera: `${snapshot}/image`,
    camera_kind: "snapshot",
  });
  await user.selectOptions(format(), "snapshot");
  noTest("Test snapshot");
  expect(api.sent("POST", "/api/printers")).toEqual([]);
});

test("saved URLs stay private even when testing a changed format or replacing just the still", async () => {
  const { api, user } = await edit({ camera, camera_config });
  api.route(route, { body: frame });
  await user.click(button("Test camera"));
  await screen.findByText(/640 × 360/);
  expect(nth(api.sent("POST", path), 0).body).toEqual({ source: "saved", printer_id: "1" });
  await user.selectOptions(format(), "auto");
  expect(screen.queryByText(/640 × 360/)).toBeNull();
  await user.click(button("Test camera"));
  expect(nth(api.sent("POST", path), 1).body).toEqual({ source: "saved", printer_id: "1", camera_kind: "auto" });
  await user.click(button("Test snapshot"));
  expect(nth(api.sent("POST", path), 2).body).toEqual({ source: "snapshot", printer_id: "1" });
  await user.type(still(), "https://other.example/still");
  await user.click(button("Test snapshot"));
  expect(nth(api.sent("POST", path), 3).body).toEqual({
    source: "url",
    camera: "https://other.example/still",
    camera_kind: "snapshot",
  });
  await user.clear(still());
  await user.click(button("Forget the saved snapshot URL"));
  noTest("Test snapshot");
  await user.click(button("Forget the saved camera"));
  noTest();
  expect(api.sent("POST", editPath)).toEqual([]);
});

test("removing a custom Bambu feed offers its built-in camera until Keep it", async () => {
  const { api, user } = await edit({ camera, camera_config, model: x1cModel });
  await user.click(button("Forget the saved camera"));
  noTest("Test snapshot");
  await user.click(button("Test camera"));
  await screen.findByText(/Printer or camera not found/);
  expect(nth(api.sent("POST", path), 0).body).toEqual({ source: "builtin", printer_id: "1" });
  await user.click(button("Keep it"));
  expect(screen.queryByText(/Printer or camera not found/)).toBeNull();
  expect(screen.queryByText(/saved printer connection/)).toBeNull();
});

test("a draft error never echoes detail, clears on input, and can be retried without saving", async () => {
  const { api, user } = await add(coreOneModel);
  const secret = crypto.randomUUID();
  api.route(route, { status: 422, body: { error: "camera", detail: secret } });
  await user.type(still(), `ftp://still.example/?token=${secret}`);
  noTest();
  await user.click(button("Test snapshot"));
  expect((await screen.findByText(/HTTP or HTTPS for JPEG snapshots/)).textContent).not.toContain(secret);
  await user.type(still(), "2");
  expect(screen.queryByText(/HTTP or HTTPS for JPEG snapshots/)).toBeNull();
  await user.clear(still());
  noTest("Test snapshot");
  await user.type(still(), `${snapshot}/image`);
  api.route(route, { status: 502, body: { error: "page" } });
  await user.click(button("Test snapshot"));
  await screen.findByText(/web page/);
  api.route(route, { body: { ...frame, kind: "snapshot" } });
  await user.click(button("Test snapshot"));
  await screen.findByText(/640 × 360/);
  expect(screen.queryByText(/web page/)).toBeNull();
});

test("editing or leaving cancels the pending check, even for the same URL scheme", async () => {
  const { api, user } = await add(coreOneModel);
  const requests: AbortSignal[] = [];
  api.route(route, (_, init) => {
    if (init?.signal) requests.push(init.signal);
    return new Promise(() => {});
  });
  await user.type(primary(), "rtsp://camera.example/live");
  await user.click(button("Test camera"));
  expect(button("Test camera")).toHaveProperty("disabled", true);
  await user.type(primary(), "2");
  expect(nth(requests, 0).aborted).toBe(true);
  expect(button("Test camera")).toHaveProperty("disabled", false);
  await user.click(button("Test camera"));
  await user.click(button("Cancel"));
  expect(nth(requests, 1).aborted).toBe(true);
  expect(api.sent("POST", "/api/printers")).toEqual([]);
});

test("only a picked USB device can be tested; changing the device clears its result", async () => {
  const { api, user } = await add(x1cModel);
  noTest();
  const devices = [
    { id: "a", name: "Front" },
    { id: "b", name: "Rear" },
  ];
  api.route(`GET ${devicesPath}`, { body: { devices } });
  api.route(route, { body: { ...frame, kind: "usb" } });
  await user.click(source("USB camera"));
  const picker = screen.getByRole("combobox", { name: "USB device" });
  await screen.findByRole("option", { name: "Front" });
  noTest();
  await user.selectOptions(picker, "b");
  await user.click(button("Test camera"));
  await screen.findByText(/USB.*640 × 360/);
  expect(nth(api.sent("POST", path), 0).body).toEqual({ source: "usb", usb_id: "b" });
  await user.selectOptions(picker, "a");
  expect(screen.queryByText(/640 × 360/)).toBeNull();
  api.route(route, { status: 502, body: { error: "unreachable" } });
  await user.click(button("Test camera"));
  await screen.findByText(/USB camera unavailable.*Prism3D host/);
  api.route(`GET ${devicesPath}`, { body: { devices: [] } });
  await user.click(button("Refresh"));
  await screen.findByText(/The selected USB camera is unavailable/);
  expect(screen.queryByText(/USB camera unavailable.*Prism3D host/)).toBeNull();
  noTest();
});

test("Moonraker checks the selected camera, omitting the UID for Automatic", async () => {
  const front = { uid: "front", name: "Front", enabled: true, kind: "mjpeg", service: "mjpegstreamer" } as const;
  const rear = { ...front, uid: "rear", name: "Rear" };
  const { api, user } = await edit({
    camera,
    camera_config,
    camera_choices: { source: "custom", automatic: "front", cameras: [front, rear] },
  });
  api.route(route, { body: { ...frame, kind: "webrtc" } });
  await user.click(source("Automatic"));
  noTest("Test snapshot");
  await user.click(button("Test camera"));
  await screen.findByText(/WebRTC.*640 × 360/);
  expect(nth(api.sent("POST", path), 0).body).toEqual({ source: "discovered", printer_id: "1" });
  await user.click(source("A specific camera"));
  expect(screen.queryByText(/640 × 360/)).toBeNull();
  await user.click(source("Rear"));
  await user.click(button("Test camera"));
  expect(nth(api.sent("POST", path), 1).body).toEqual({ source: "discovered", printer_id: "1", uid: "rear" });
  await user.click(source("Disabled"));
  noTest();
});

test("a new discovery report invalidates the test of an unsaved choice even when the UID stays", async () => {
  const front = { uid: "front", name: "Front", enabled: true, kind: "mjpeg", service: "mjpegstreamer" } as const;
  const report = (revision: string) =>
    printer({
      camera,
      camera_config,
      camera_choices: { source: "custom", automatic: "front", cameras: [front], revision },
    });
  const api = workshop([report("before")]);
  const changes = api.stream("/api/printers/events");
  api.route(route, { body: frame });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("button", { name: "Actions for U1" }));
  await user.click(button("Edit printer"));
  await user.click(source("Automatic"));
  await user.click(button("Test camera"));
  await screen.findByText(/640 × 360/);
  await act(async () => changes.send("printer", report("after")));
  expect(screen.queryByText(/640 × 360/)).toBeNull();
  expect(source("Automatic").checked).toBe(true);
});

test("Bambu tests the saved printer connection, not draft settings, and distinguishes a closed port from no frame", async () => {
  const { api, user } = await edit({ model: x1cModel, serial: "00M09A350100123" });
  await user.type(screen.getByLabelText("Address"), "2");
  await user.type(screen.getByLabelText("LAN access code"), "12345678");
  expect(screen.getByText(/saved printer connection/)).toBeTruthy();
  api.route(route, { status: 502, body: { error: "liveview", port: 322 } });
  await user.click(button("Test camera"));
  expect((await screen.findByText(/LAN Mode Liveview/)).getAttribute("data-outcome")).toBe("liveview");
  expect(nth(api.sent("POST", path), 0).body).toEqual({ source: "builtin", printer_id: "1" });
  api.route(route, { status: 502, body: { error: "no_frame", port: 322 } });
  await user.click(button("Test camera"));
  await screen.findByText(/322.*open.*no usable frame/i);
  api.route(route, { body: { ...frame, kind: "rtsp", port: 322 } });
  await user.click(button("Test camera"));
  expect((await screen.findByText(/640 × 360/)).textContent).toBe(
    "RTSP frame received · 640 × 360 · 20 KiB JPEG · 42 ms · Port 322",
  );
  await user.type(primary(), "rtsp://other.example/live");
  expect(screen.queryByText(/saved printer connection/)).toBeNull();
  expect(screen.queryByText(/640 × 360/)).toBeNull();
  await user.click(button("Test camera"));
  expect(nth(api.sent("POST", path), 3).body).toEqual({
    source: "url",
    camera: "rtsp://other.example/live",
    camera_kind: "auto",
  });
});
