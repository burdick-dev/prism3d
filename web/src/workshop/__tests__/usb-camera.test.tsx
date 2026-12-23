import { afterEach, beforeEach, expect, test } from "bun:test";
import { resolveObjectURL } from "node:buffer";
import { act, fireEvent, render as guest, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { nth } from "../../__tests__/items";
import type { PrinterModel } from "../data/printers";
import { WorkshopScreen } from "../screen";
import { add, button, devicesPath, edit as editPrinter, source, still } from "./camera-form";
import { coreOneModel, printer, u1Model, x1cModel } from "./fixtures";
import { workshop } from "./workshop-api";

const front = { id: crypto.randomUUID(), name: "Front camera" };
const side = { id: crypto.randomUUID(), name: "Side camera" };
const camera = { kind: "usb", shown: "USB camera", revision: "a" } as const;
const snapshot = "https://still.example";
const device = () => screen.getByRole<HTMLSelectElement>("combobox", { name: "USB device" });

class CameraSocket {
  static current: CameraSocket;
  onmessage?: (event: { data: unknown }) => void;
  onclose?: () => void;
  closed = false;
  constructor(readonly url: string) {
    CameraSocket.current = this;
  }
  close() {
    this.closed = true;
  }
  sendFrame() {
    act(() => this.onmessage?.({ data: new ArrayBuffer(8) }));
  }
}

const scope = globalThis as unknown as Record<string, unknown>;
const original = scope["WebSocket"];
beforeEach(() => {
  scope["WebSocket"] = CameraSocket;
});
afterEach(() => {
  scope["WebSocket"] = original;
});

function edit(model: PrinterModel, devices = [front, side]) {
  return editPrinter(
    {
      model,
      serial: model === x1cModel ? "00M09A350100123" : undefined,
      camera,
      camera_config: { custom: false, kind: "auto", usb_id: front.id, snapshot },
      camera_choices: model === u1Model ? { source: `usb:${front.id}`, automatic: null, cameras: [] } : undefined,
    },
    devices,
  );
}

test("only USB requests host devices; a refresh after an empty list still needs an explicit choice", async () => {
  const { api, user } = await add(u1Model);
  expect(api.sent("GET", devicesPath)).toEqual([]);
  expect(screen.queryByRole("combobox", { name: "USB device" })).toBeNull();
  api.route(`GET ${devicesPath}`, (_, init) => ({ body: { devices: init?.cache === "no-store" ? [] : [side] } }));
  await user.click(source("USB camera"));
  await waitFor(() => expect(button("Refresh")).toHaveProperty("disabled", false));
  const choices = within(device());
  const values = () => choices.getAllByRole<HTMLOptionElement>("option").map((option) => option.value);
  const placeholder = choices.getByRole<HTMLOptionElement>("option", { name: "Choose a camera" });
  expect(values()).toEqual([""]);
  expect(placeholder.disabled).toBe(true);
  // Host enumeration and the save payload don't tell the operator who can see the images.
  expect(screen.getByText(/Anyone in this workshop/).textContent).toMatch(/USB cameras.*finish photos/);
  api.route(`GET ${devicesPath}`, { body: { devices: [front] } });
  await user.click(button("Refresh"));
  const found = await choices.findByRole<HTMLOptionElement>("option", { name: front.name });
  expect(found.value).toBe(front.id);
  expect(values()).toEqual(["", front.id]);
  expect(device().value).toBe("");
  expect(device().required).toBe(true);
  await user.click(button("Connect"));
  expect(screen.getByRole("heading", { name: "Add printer" })).toBeTruthy();
  expect(api.sent("POST", "/api/printers")).toEqual([]);
  await user.selectOptions(device(), front.id);
  await user.type(still(), `${snapshot}/photo`);
  expect(screen.queryByText("Show preview")).toBeNull();
  await user.click(button("Connect"));
  await screen.findByRole("heading", { name: "Printers" });
  expect(nth(api.sent("POST", "/api/printers"), 0).body).toEqual({
    model: u1Model.id,
    name: "Bench",
    location: "",
    address: "bench.local",
    token: "",
    camera_source: `usb:${front.id}`,
    snapshot_url: `${snapshot}/photo`,
  });
});

test("a failed lookup can recover, and a disconnected draft can be replaced after a refused save", async () => {
  const { api, user } = await add(coreOneModel);
  await user.type(screen.getByLabelText("API key"), crypto.randomUUID());
  api.route(`GET ${devicesPath}`, { status: 503 });
  await user.click(source("USB camera"));
  await screen.findByText(/Could not load USB cameras/);
  api.route(`GET ${devicesPath}`, { body: { devices: [front] } });
  await user.click(button("Refresh"));
  await user.selectOptions(device(), await screen.findByRole("option", { name: front.name }));
  api.route("POST /api/printers", { status: 422, body: { error: "usb_camera", detail: front.id } });
  await user.click(button("Connect"));
  const alert = await screen.findByRole("alert");
  expect(alert.getAttribute("data-error")).toBe("usbCamera");
  expect(alert.textContent).not.toContain(front.id);
  api.route(`GET ${devicesPath}`, { body: { devices: [side] } });
  await user.click(button("Refresh"));
  await screen.findByRole("option", { name: side.name });
  expect(device().value).toBe("");
  await user.selectOptions(device(), side.id);
  api.route("POST /api/printers", { status: 201, body: { id: "9" } });
  await user.click(button("Connect"));
  await screen.findByRole("heading", { name: "Printers" });
  expect(nth(api.sent("POST", "/api/printers"), 1).body).toMatchObject({ camera_source: `usb:${side.id}` });
});

test("a Bambu connection check omits USB details; only saving selects the device", async () => {
  const { api, user } = await add(x1cModel);
  const check = "/api/printers/bambu-check";
  api.route(`POST ${check}`, { body: { developer_mode: "on" } });
  api.route(`GET ${devicesPath}`, { body: { devices: [front] } });
  await user.click(source("USB camera"));
  await user.type(screen.getByLabelText("Serial number"), "00M09A350100123");
  await user.type(screen.getByLabelText("LAN access code"), "12345678");
  await user.selectOptions(device(), await screen.findByRole("option", { name: front.name }));
  await user.click(button("Check connection"));
  await screen.findByRole("heading", { name: "Developer Mode is on" });
  expect(nth(api.sent("POST", check), 0).body).not.toHaveProperty("camera_source");
  await user.click(button("Save printer"));
  await screen.findByRole("heading", { name: "Printers" });
  const body = nth(api.sent("POST", "/api/printers"), 0).body;
  expect(body).toMatchObject({ camera_source: `usb:${front.id}`, bambu_controls: "verified" });
  expect(body).not.toHaveProperty("camera");
});

test.each([u1Model, coreOneModel, x1cModel])(
  "editing %o preserves a missing USB camera without reasserting it",
  async (model) => {
    const { user, save } = await edit(model, [side]);
    await screen.findByText(/The saved USB camera is unavailable/);
    expect(source("USB camera").checked).toBe(true);
    expect(device().value).toBe(front.id);
    expect(still().placeholder).toBe(snapshot);
    await user.type(screen.getByLabelText("Printer name"), " Lab");
    const body = await save();
    for (const field of ["camera_source", "initial_camera_source", "usb_id", "camera", "forget_camera", "snapshot_url"])
      expect(body).not.toHaveProperty(field);
  },
);

test("choosing a different USB camera drops the old still, its draft and any saved preview", async () => {
  const { user, save } = await edit(u1Model);
  await screen.findByRole("option", { name: front.name });
  expect(device().value).toBe(front.id);
  await user.click(button("Show preview"));
  expect(screen.getByRole("img", { name: "Live camera" })).toBeTruthy();
  await user.type(still(), `${snapshot}/discard`);
  await user.selectOptions(device(), side.id);
  expect(screen.queryByText("Show preview")).toBeNull();
  expect(screen.queryByRole("img", { name: "Live camera" })).toBeNull();
  expect(still().value).toBe("");
  expect(still().placeholder).not.toBe(snapshot);
  expect(screen.getByText(/clears the saved snapshot URL/)).toBeTruthy();
  const body = await save();
  expect(body).toMatchObject({ camera_source: `usb:${side.id}` });
  expect(body).not.toHaveProperty("snapshot_url");
});

test("a failed refresh keeps the last device list marked stale; editing only the still leaves USB alone", async () => {
  const { api, user, save } = await edit(coreOneModel);
  await screen.findByRole("option", { name: front.name });
  api.route(`GET ${devicesPath}`, { body: { devices: [{ name: "Missing ID" }] } });
  await user.click(button("Refresh"));
  await screen.findByText(/list may be out of date/);
  expect(device().value).toBe(front.id);
  await user.type(still(), `${snapshot}/new`);
  const body = await save();
  expect(body).toMatchObject({ snapshot_url: `${snapshot}/new` });
  expect(body).not.toHaveProperty("camera_source");
  expect(body).not.toHaveProperty("forget_camera");
});

test("replacing a saved Bambu URL with USB clears the saved format and old still", async () => {
  const { user, save } = await editPrinter(
    {
      model: x1cModel,
      serial: "00M09A350100123",
      camera: { kind: "mjpeg", shown: "https://camera.example" },
      camera_config: { custom: true, kind: "mjpeg", snapshot },
    },
    [side],
  );
  await user.click(source("USB camera"));
  await user.selectOptions(device(), await screen.findByRole("option", { name: side.name }));
  expect(screen.queryByLabelText("Camera format")).toBeNull();
  expect(screen.getByText(/clears the saved snapshot URL/)).toBeTruthy();
  const body = await save();
  expect(body).toMatchObject({ camera_source: `usb:${side.id}` });
  for (const field of ["camera", "camera_kind", "snapshot_url", "forget_camera", "bambu_controls"])
    expect(body).not.toHaveProperty(field);
});

test("switching a saved USB camera back to Automatic clears its still", async () => {
  const { user, save } = await edit(u1Model, []);
  expect(source("USB camera").checked).toBe(true);
  await user.click(source("Automatic"));
  expect(screen.getByText(/clears the saved snapshot URL/)).toBeTruthy();
  expect(await save()).toMatchObject({ camera_source: "automatic" });
});

test.each([
  [coreOneModel, "Camera URL"],
  [x1cModel, "Built-in camera or URL"],
] as const)("switching %o back to %s forgets USB without sending a source", async (model, label) => {
  const { user, save } = await edit(model);
  await user.click(source(label));
  expect(screen.getByText(/clears the saved snapshot URL/)).toBeTruthy();
  const body = await save();
  expect(body).toMatchObject({ forget_camera: true });
  expect(body).not.toHaveProperty("camera_source");
  expect(body).not.toHaveProperty("snapshot_url");
});

test("a PrusaLink URL replaces USB instead of forgetting both", async () => {
  const { user, save } = await edit(coreOneModel);
  await user.click(source("Camera URL"));
  const url = "https://camera.example/live";
  await user.type(screen.getByLabelText("Camera URL (optional)"), url);
  await user.type(still(), `${snapshot}/new`);
  const body = await save();
  expect(body).toMatchObject({ camera: url, snapshot_url: `${snapshot}/new` });
  expect(body).not.toHaveProperty("camera_source");
  expect(body).not.toHaveProperty("forget_camera");
});

test("a guest without device details can play and retry a disconnected USB feed through Prism3D", async () => {
  const api = workshop([printer({ camera: { ...camera, shown: "" } })]);
  const user = userEvent.setup();
  guest(<WorkshopScreen />);
  await user.click(await screen.findByRole("button", { name: "Camera on U1" }));
  expect(screen.getByText("USB camera · through Prism3D")).toBeTruthy();
  const image = () => screen.getByRole<HTMLImageElement>("img", { name: "Live camera" });
  const first = CameraSocket.current;
  expect(first.url).toBe("ws://localhost/api/printers/1/camera/stream");
  first.sendFrame();
  const url = image().src;
  expect(resolveObjectURL(url)?.type).toBe("image/jpeg");
  fireEvent.load(image());
  expect(screen.getByText("Live")).toBeTruthy();
  first.sendFrame();
  expect(resolveObjectURL(url)).toBeUndefined();
  const last = image().src;
  act(() => first.onclose?.());
  expect(resolveObjectURL(last)).toBeUndefined();
  expect(screen.queryByText("Live")).toBeNull();
  expect(screen.queryByRole("img", { name: "Live camera" })).toBeNull();
  expect((await screen.findByRole("alert")).getAttribute("data-state")).toBe("usb-unavailable");
  await user.click(button("Try again"));
  CameraSocket.current.sendFrame();
  fireEvent.load(image());
  expect(screen.getByText("Live")).toBeTruthy();
  expect(api.sent("GET", devicesPath)).toEqual([]);
  fireEvent.error(image());
  expect(CameraSocket.current.closed).toBe(true);
  await user.click(button("Try again"));
  act(() => CameraSocket.current.onmessage?.({ data: '{"error":"unreachable"}' }));
  expect(screen.getByRole("alert").getAttribute("data-state")).toBe("usb-unavailable");
});
