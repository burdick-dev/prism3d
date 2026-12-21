import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { fireEvent, render, screen } from "../../__tests__/as-admin";
import type { Printer, PrinterModel } from "../data/printers";
import { WorkshopScreen } from "../screen";
import { coreOneModel, printer, u1Model, x1cModel } from "./fixtures";
import { openAdd, workshop } from "./workshop-api";

const camera = { kind: "mjpeg", shown: "https://camera.example" } as const;
const snapshot = "https://still.example";
const custom = { custom: true, kind: "mjpeg", snapshot } as const;
const button = (name: string) => screen.getByRole("button", { name });
const source = (name: string) => screen.getByRole("radio", { name });
const format = () => screen.getByRole("combobox", { name: "Camera format" });
const primary = () => screen.getByRole<HTMLInputElement>("textbox", { name: /Camera URL/ });
const still = () => screen.getByRole<HTMLInputElement>("textbox", { name: "Snapshot URL (optional)" });
const editPath = "/api/printers/1";

async function edit(overrides: Partial<Printer>) {
  const api = workshop([printer(overrides)]);
  api.route(`POST ${editPath}`, { status: 204 });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("button", { name: "Actions for U1" }));
  await user.click(button("Edit printer"));
  async function save() {
    await user.click(button("Save changes"));
    await screen.findByRole("heading", { name: "Printers" });
    return api.sent("POST", editPath)[0].body;
  }
  return { api, user, save };
}

async function add(model: PrinterModel) {
  const api = workshop([]);
  api.route("GET /api/printer-models", { body: [model] });
  api.route("POST /api/printers", { status: 201, body: { id: "9" } });
  const user = await openAdd();
  await user.type(await screen.findByLabelText("Printer name"), "Bench");
  await user.type(screen.getByLabelText("Address"), "bench.local");
  return { api, user };
}

test("a custom Moonraker HTTP address can be a JPEG feed without an obvious file extension", async () => {
  const { api, user } = await add(u1Model);
  await user.click(source("Custom URL"));
  const url = "https://camera.example/frame";
  await user.type(primary(), url);
  await user.selectOptions(format(), "snapshot");
  expect(screen.queryByLabelText(/Snapshot URL/)).toBeNull();
  expect(screen.getByText(/Anyone in this workshop/).textContent).toContain("finish photos");
  await user.click(button("Connect"));
  await screen.findByRole("heading", { name: "Printers" });
  const body = api.sent("POST", "/api/printers")[0].body;
  expect(body).toMatchObject({ camera_source: "custom", camera: url, camera_kind: "snapshot" });
  expect(body).not.toHaveProperty("snapshot_url");
});

test("adding a shared PrusaLink printer can provide just a snapshot URL", async () => {
  const { api, user } = await add(coreOneModel);
  await user.type(screen.getByLabelText("API key"), crypto.randomUUID());
  await user.type(still(), `${snapshot}/photo.jpg`);
  await user.click(button("Connect"));
  await screen.findByRole("heading", { name: "Printers" });
  const body = api.sent("POST", "/api/printers")[0].body;
  expect(body).toMatchObject({ snapshot_url: `${snapshot}/photo.jpg` });
  expect(body).not.toHaveProperty("camera_source");
  expect(body).not.toHaveProperty("camera_kind");
});

test("Bambu checks only the printer before saving a separate snapshot and custom live stream", async () => {
  const { api, user } = await add(x1cModel);
  const path = "/api/printers/bambu-check";
  api.route(`POST ${path}`, { body: { developer_mode: "on" } });
  await user.type(screen.getByLabelText("Serial number"), "00M09A350100123");
  await user.type(screen.getByLabelText("LAN access code"), "12345678");
  const url = `https://camera.example/frame?key=${crypto.randomUUID()}`;
  await user.type(primary(), url);
  await user.selectOptions(format(), "mjpeg");
  await user.type(still(), `${snapshot}/photo.jpg`);
  await user.click(button("Check connection"));
  await screen.findByRole("heading", { name: "Developer Mode is on" });
  const checked = api.sent("POST", path)[0].body;
  for (const field of ["camera", "camera_kind", "snapshot_url"]) expect(checked).not.toHaveProperty(field);
  await user.click(button("Save printer"));
  await screen.findByRole("heading", { name: "Printers" });
  expect(api.sent("POST", "/api/printers")[0].body).toMatchObject({
    camera: url,
    camera_kind: "mjpeg",
    snapshot_url: `${snapshot}/photo.jpg`,
    bambu_controls: "verified",
  });
});

test("editing never submits display text or reasserts a saved camera format on an unrelated change", async () => {
  const { user, save } = await edit({ camera, camera_config: custom });
  expect(primary().value).toBe("");
  expect(primary().placeholder).toBe(camera.shown);
  expect(still().value).toBe("");
  expect(still().placeholder).toBe(snapshot);
  expect(format()).toHaveProperty("value", "mjpeg");
  await user.type(screen.getByLabelText("Printer name"), " Lab");
  const body = await save();
  expect(body).not.toHaveProperty("camera_kind");
  expect(body).not.toHaveProperty("camera_source");
  expect(body).not.toHaveProperty("snapshot_url");
  expect(JSON.stringify(body)).not.toContain(".example");
});

test("replacing a camera starts with auto and explicitly clears the old still address", async () => {
  const { user, save } = await edit({ camera, camera_config: custom });
  await user.type(primary(), "http://other.example/view");
  expect(format()).toHaveProperty("value", "auto");
  expect(still().placeholder).not.toContain(snapshot);
  expect(screen.getByText(/clears the saved snapshot URL/)).toBeTruthy();
  await user.clear(primary());
  expect(format()).toHaveProperty("value", "mjpeg");
  expect(still().placeholder).toBe(snapshot);
  await user.type(primary(), "rtsp://other.example/live");
  expect(screen.queryByLabelText("Camera format")).toBeNull();
  const body = await save();
  expect(body).toMatchObject({ camera: "rtsp://other.example/live" });
  expect(body).not.toHaveProperty("camera_kind");
  expect(body).not.toHaveProperty("snapshot_url");
});

test("changing the saved HTTP format to snapshots drops a secondary draft and does not resubmit the URL", async () => {
  const { user, save } = await edit({ camera, camera_config: custom, model: coreOneModel });
  await user.type(still(), "https://other.example/stills");
  await user.selectOptions(format(), "snapshot");
  expect(screen.queryByLabelText(/Snapshot URL/)).toBeNull();
  expect(screen.getByText(/clears the saved snapshot URL/)).toBeTruthy();
  const body = await save();
  expect(body).toMatchObject({ camera_kind: "snapshot" });
  expect(body).not.toHaveProperty("snapshot_url");
  expect(JSON.stringify(body)).not.toContain(".example");
});

test("returning to Auto warns when the saved URL implies a snapshot-only camera", async () => {
  const camera_config = { ...custom, auto_snapshot: true };
  const { user, save } = await edit({ camera, camera_config });
  expect(still().placeholder).toBe(snapshot);
  await user.selectOptions(format(), "auto");
  expect(screen.queryAllByLabelText(/Snapshot URL/)).toHaveLength(0);
  expect(screen.getByText(/clears the saved snapshot URL/)).toBeTruthy();
  expect(await save()).toMatchObject({ camera_kind: "auto" });
});

test("a saved JPEG override can return to auto without replacing the address", async () => {
  const { user, save } = await edit({
    camera: { ...camera, kind: "snapshot" },
    camera_config: { custom: true, kind: "snapshot" },
  });
  await user.click(button("Show preview"));
  const image = screen.getByRole("img", { name: "Camera snapshots" });
  fireEvent.load(image);
  expect(screen.getByText("Snapshots · ~1 s")).toBeTruthy();
  await user.selectOptions(format(), "auto");
  expect(image.getAttribute("src")).toBeNull();
  expect(await save()).toMatchObject({ camera_kind: "auto" });
});

test("an inferred JPEG can be forced to MJPEG and paired with another still on Bambu", async () => {
  const { user, save } = await edit({
    model: x1cModel,
    serial: "00M09A350100123",
    camera: { ...camera, kind: "snapshot" },
    camera_config: { custom: true, kind: "auto" },
  });
  expect(primary().placeholder).toBe(camera.shown);
  expect(format()).toHaveProperty("value", "auto");
  expect(screen.queryByLabelText(/Snapshot URL/)).toBeNull();
  await user.selectOptions(format(), "mjpeg");
  await user.type(still(), `${snapshot}/new`);
  const body = await save();
  expect(body).toMatchObject({ camera_kind: "mjpeg", snapshot_url: `${snapshot}/new` });
  expect(body).not.toHaveProperty("bambu_controls");
});

test("a rejected snapshot never echoes secrets or previews a draft; the corrected URL can be saved", async () => {
  const { user, api } = await edit({ camera, camera_config: custom });
  const secret = crypto.randomUUID();
  api.route(`POST ${editPath}`, { status: 422, body: { error: "camera", detail: secret } });
  await user.type(still(), `ftp://camera.example/path?token=${secret}`);
  await user.click(button("Save changes"));
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toContain("HTTP or HTTPS for JPEG snapshots");
  expect(alert.textContent?.includes(secret)).toBe(false);
  expect(window.location.href.includes(secret)).toBe(false);
  expect(screen.queryByText("Show preview")).toBeNull();
  await user.clear(still());
  await user.type(still(), `${snapshot}/new`);
  api.route(`POST ${editPath}`, { status: 204 });
  await user.click(button("Save changes"));
  await screen.findByRole("heading", { name: "Printers" });
  const body = api.sent("POST", editPath)[1].body;
  expect(body).toMatchObject({ snapshot_url: `${snapshot}/new` });
  expect(JSON.stringify(body).includes(secret)).toBe(false);
});

test("a standalone still is not also a custom live URL and can be forgotten independently", async () => {
  const { user, save } = await edit({
    model: coreOneModel,
    camera: { kind: "snapshot", shown: snapshot },
    camera_config: { custom: false, kind: "auto", snapshot },
  });
  expect(screen.queryByText("Forget the saved camera")).toBeNull();
  expect(primary().placeholder).not.toContain(snapshot);
  expect(still().placeholder).toBe(snapshot);
  await user.click(button("Forget the saved snapshot URL"));
  await user.click(button("Keep it"));
  expect(still().placeholder).toBe(snapshot);
  await user.click(button("Forget the saved snapshot URL"));
  const body = await save();
  expect(body).toMatchObject({ forget_snapshot_url: true });
  expect(body).not.toHaveProperty("forget_camera");
  expect(body).not.toHaveProperty("snapshot_url");
});

const detected = { uid: "front", name: "Front", service: "mjpegstreamer", kind: "mjpeg", enabled: true } as const;
const automatic = {
  camera,
  camera_config: { custom: false, kind: "auto", snapshot },
  camera_choices: { source: "automatic", automatic: "front", cameras: [detected] },
} as const;

test("automatic and pinned cameras accept their own still, not a draft carried over from another choice", async () => {
  const { user, save } = await edit(automatic);
  expect(still().placeholder).toBe(snapshot);
  await user.type(still(), `${snapshot}/discard`);
  await user.click(source("A specific camera"));
  expect(still().value).toBe("");
  expect(still().placeholder).not.toContain(snapshot);
  expect(screen.getByText(/clears the saved snapshot URL/)).toBeTruthy();
  await user.type(still(), `${snapshot}/new`);
  expect(await save()).toMatchObject({ camera_source: "uid:front", snapshot_url: `${snapshot}/new` });
});

test("Disabled never offers or submits JPEG settings, even after typing a replacement", async () => {
  const { user, save } = await edit(automatic);
  await user.type(still(), `${snapshot}/discard`);
  await user.click(source("Disabled"));
  expect(screen.queryByLabelText(/Snapshot URL/)).toBeNull();
  const body = await save();
  expect(body).toMatchObject({ camera_source: "disabled" });
  expect(body).not.toHaveProperty("snapshot_url");
});

test("forgetting the primary also withdraws the still and preview", async () => {
  const { user, save } = await edit({ camera, camera_config: custom });
  await user.click(button("Forget the saved camera"));
  expect(screen.queryByLabelText(/Snapshot URL/)).toBeNull();
  expect(screen.queryByText("Show preview")).toBeNull();
  await user.click(button("Keep it"));
  expect(still().placeholder).toBe(snapshot);
  await user.click(button("Forget the saved camera"));
  const body = await save();
  expect(body).toMatchObject({ forget_camera: true });
  expect(body).not.toHaveProperty("camera_kind");
  expect(body).not.toHaveProperty("snapshot_url");
});
