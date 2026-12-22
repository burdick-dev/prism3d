import { expect, test } from "bun:test";
import { resolveObjectURL } from "node:buffer";
import { render as guest } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { act, render, screen, waitFor, within } from "../../__tests__/as-admin";
import { render as member } from "../../__tests__/as-member";
import { nth } from "../../__tests__/items";
import { STREAM } from "../data/changes";
import { combineFleet, snapshotSource } from "../data/prusa-links";
import { successfulPrinterList } from "../data/query";
import { WorkshopScreen } from "../screen";
import { coreOneModel, printer } from "./fixtures";
import { workshop } from "./workshop-api";

const path = "/api/printers/prusa-connect";
const photo = `${path}/snapshot`;
const target = {
  id: "52038799-aa3a-45ca-ad08-125850ea35a2",
  account_id: "e025628b-35c3-48f5-aaf4-e13c8f2c9f7e",
  revision: "d3298caf-16ca-46af-9776-84d5e4e59dcd",
};
const labels = { name: "Home Core", location: null };
const core = {
  ...target,
  ...labels,
  model: "COREONE",
  connection: "Private account",
  state: "IDLE",
  online: true,
  checked_at: new Date().toISOString(),
  cloud_snapshots: true,
};
const local = printer({
  id: "4551948d-99a1-401f-8ace-98fc53279ff9",
  name: "Workshop Core",
  model: coreOneModel,
  connection_revision: "4d5044e6-6358-4c53-a5a5-e9e14877f11f",
});
const linked = { ...core, local_id: local.id, local_revision: local.connection_revision };
const buddy = {
  can_manage_camera: true,
  camera: { id: "5d62ec87-ecac-4480-9776-ebec51845f67", kind: "rtsp", shown: "rtsp://192.168.1.72/live" },
};

function picture(age: number) {
  return {
    headers: {
      "Content-Type": "image/jpeg",
      "X-Prusa-Captured-At": new Date(Date.now() - age * 1000).toISOString(),
      "X-Prusa-Age-Seconds": String(age),
    },
    body: new Blob([new Uint8Array([0xff, 0xd8, 0xff, 0xd9])], { type: "image/jpeg" }),
  };
}

function open(binding: object = core, shared = [] as (typeof local)[], mount = render) {
  const api = workshop(shared);
  const stream = api.stream(STREAM);
  api.route(`GET ${path}`, { body: { printers: [binding] } });
  api.route(`POST ${path}/poll`, { status: 204 });
  api.route(`POST ${photo}`, picture(120));
  const view = mount(<WorkshopScreen />);
  const user = userEvent.setup();
  const click = async (name: string) => user.click(await screen.findByRole("button", { name }));
  return { api, stream, view, user, click };
}

const image = { name: "Prusa Connect snapshot" };
const toggle = { name: "Prusa Connect snapshots" };
const view = { name: "View snapshot" };
async function photoUrl() {
  return (await screen.findByRole<HTMLImageElement>("img", image)).src;
}

test("a member can request a private still without a camera IP, refresh it, and discard it", async () => {
  const { api, click } = open(core, [], member);
  await screen.findByRole("button", view);
  expect(screen.getByText("Private · Prusa Connect")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Camera on/ })).toBeNull();
  expect(api.sent("POST", photo)).toEqual([]);
  await click(view.name);
  const first = await photoUrl();
  expect(resolveObjectURL(first)?.type).toBe("image/jpeg");
  expect(screen.getByText("Captured 2m ago")).toBeTruthy();
  expect(screen.queryByText("Stale")).toBeNull();
  expect(api.sent("POST", photo)[0]).toMatchObject({ body: target, query: "" });
  const newer = picture(15);
  api.route(`POST ${photo}`, newer);
  await click("Refresh snapshot");
  expect(resolveObjectURL(first)).toBeUndefined();
  const second = await photoUrl();
  expect(screen.getByText("Captured 15s ago").getAttribute("datetime")).toBe(newer.headers["X-Prusa-Captured-At"]);
  await click("Close snapshot");
  expect(resolveObjectURL(second)).toBeUndefined();
  expect(screen.queryByRole("img", image)).toBeNull();
  expect(screen.getByRole("button", view)).toBeTruthy();
  expect(api.sent("POST", `${path}/refresh`)).toEqual([]);
});

test("the displayed age and stale warning advance without fetching another picture on a status poll", async () => {
  const { api, click } = open();
  api.route(`POST ${photo}`, picture(299));
  await click(view.name);
  await screen.findByText("Captured 4m ago");
  expect(screen.queryByText("Stale")).toBeNull();
  await screen.findByText("Stale", {}, { timeout: 2600 });
  expect(screen.getByText("Captured 5m ago")).toBeTruthy();
  expect(api.sent("POST", `${path}/poll`)).not.toHaveLength(0);
  expect(api.sent("POST", photo)).toHaveLength(1);
});

test("linked cards use the private binding when local or cloud readings lead, even without a live camera", async () => {
  const { api, click, stream } = open(linked, [local]);
  await screen.findByText(/PrusaLink \+ Prusa Connect · synced/);
  await click(view.name);
  const url = await photoUrl();
  expect(screen.getAllByRole("article")).toHaveLength(1);
  await act(async () => stream.send("printer", { ...local, status: "unavailable" }));
  await screen.findByText(/Prusa Connect only · synced/);
  expect(resolveObjectURL(url)).toBeUndefined();
  await click(view.name);
  await photoUrl();
  expect(api.sent("POST", photo).map(({ body }) => body)).toEqual([target, target]);
  expect(successfulPrinterList()).toEqual([{ ...local, status: "unavailable" }]);
});

test("Connect waits for a linked printer's camera settings, but not for an unlinked printer", () => {
  const standalone = { ...core, id: crypto.randomUUID() };
  const pending = combineFleet(null, [linked, standalone], null);
  expect(snapshotSource(nth(pending.fleet, 0), pending.links)).toBeUndefined();
  expect(snapshotSource(nth(pending.fleet, 1), pending.links)).toBe(standalone);
});

test("a PrusaLink camera replaces the cloud photo across layouts and status fallback", async () => {
  const { api, click, stream } = open(linked, [local]);
  await screen.findByText(/PrusaLink \+ Prusa Connect · synced/);
  await click(view.name);
  const url = await photoUrl();
  const withCamera = { ...local, camera: { kind: "rtsp", shown: "rtsp://camera.local/live" } };
  await act(async () => stream.send("printer", withCamera));
  await screen.findByRole("button", { name: `Camera on ${local.name}` });
  expect(resolveObjectURL(url)).toBeUndefined();
  expect(screen.queryByRole("img", image)).toBeNull();
  expect(screen.queryByRole("button", { name: "Refresh snapshot" })).toBeNull();
  expect(screen.queryByText("Private · Prusa Connect")).toBeNull();
  await click("Compact");
  expect(screen.queryByRole("button", view)).toBeNull();
  await click("Cameras");
  expect(screen.queryByRole("button", view)).toBeNull();
  await click("Cards");
  await act(async () => stream.send("printer", { ...withCamera, status: "unavailable" }));
  await screen.findByText(/Prusa Connect only · synced/);
  expect(screen.queryByRole("button", view)).toBeNull();
  await act(async () => stream.send("printer", local));
  await screen.findByRole("button", view);
  expect(screen.queryByRole("img", image)).toBeNull();
  expect(api.sent("POST", photo)).toHaveLength(1);
});

test("a linked PrusaLink camera suppresses cloud snapshots even with a private Buddy3D override", async () => {
  const { api } = open({ ...linked, ...buddy }, [{ ...local, camera: { kind: "mjpeg", shown: "" } }]);
  await screen.findByRole("button", { name: `Camera on ${local.name}` });
  await screen.findByText(/PrusaLink \+ Prusa Connect/);
  expect(screen.queryAllByRole("button", view)).toHaveLength(0);
  expect(api.sent("POST", photo)).toEqual([]);
});

test("a failed Buddy3D stream leaves a distinct manual choice, not an automatic cloud fallback", async () => {
  const { api, click } = open({ ...linked, ...buddy }, [local]);
  await click(`Camera on ${local.name}`);
  await screen.findByText(/can't play the camera's video/);
  expect(screen.getByText(/Buddy3D · Local RTSP/)).toBeTruthy();
  expect(api.sent("POST", photo)).toEqual([]);
  await click(view.name);
  await photoUrl();
  expect(nth(api.sent("POST", photo), 0).body).toEqual(target);
  expect(screen.getByRole("button", { name: `Camera on ${local.name}`, pressed: true })).toBeTruthy();
});

test.each([core, linked])("Cameras keeps snapshot-only printers when hiding empty rows", async (binding) => {
  const { api, click } = open(binding, binding === linked ? [local] : []);
  api.route("GET /api/printers/camera-preferences", {
    body: {
      profile_scope: "scope",
      live_feeds: "all",
      max_live_feeds: 2,
      snapshot_interval_seconds: 10,
      show_without_camera: false,
    },
  });
  await screen.findByRole("button", view);
  await click("Cameras");
  expect(screen.queryByText("No camera")).toBeNull();
  expect(api.sent("POST", photo)).toEqual([]);
  await click(view.name);
  const url = await photoUrl();
  await click(`Show full card, ${binding === linked ? local.name : core.name}`);
  expect(resolveObjectURL(url)).toBeUndefined();
  expect(screen.getByRole("button", view)).toBeTruthy();
  await click("Compact");
  expect(screen.getByRole("button", view)).toBeTruthy();
  expect(api.sent("POST", photo)).toHaveLength(1);
});

test("a member can disable snapshots in Manage Prusa Connect independently of local camera access", async () => {
  const { api, click, user } = open({ ...linked, can_manage_camera: false }, [local], member);
  await screen.findByText(/PrusaLink \+ Prusa Connect · synced/);
  await click(view.name);
  const url = await photoUrl();
  await click(`Actions for ${local.name}`);
  await click("Manage Prusa Connect");
  const dialog = within(screen.getByRole("dialog", { name: "Manage Prusa Connect" }));
  expect(dialog.queryByLabelText(/Buddy3D camera IP/)).toBeNull();
  const enabled = dialog.getByRole<HTMLInputElement>("checkbox", toggle);
  expect(enabled.checked).toBe(true);
  await user.click(enabled);
  api.route(`POST ${path}/edit`, { status: 204 });
  api.route(`GET ${path}`, { body: { printers: [{ ...linked, cloud_snapshots: false }] } });
  await click("Save changes");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(screen.queryByRole("button", view)).toBeNull();
  expect(resolveObjectURL(url)).toBeUndefined();
  expect(nth(api.sent("POST", `${path}/edit`), 0).body).toEqual({ ...target, ...labels, cloud_snapshots: false });
});

test("an admin can enable snapshots without changing Buddy3D, then save untouched settings", async () => {
  const { api, click, user } = open({ ...core, ...buddy, cloud_snapshots: false });
  await click(`Actions for ${core.name}`);
  expect(screen.queryByRole("button", view)).toBeNull();
  await click("Edit printer");
  expect(screen.getByLabelText(/Buddy3D camera IP/)).toBeTruthy();
  const enabled = screen.getByRole<HTMLInputElement>("checkbox", toggle);
  expect(enabled.checked).toBe(false);
  await user.click(enabled);
  api.route(`POST ${path}/edit`, { status: 204 });
  api.route(`GET ${path}`, { body: { printers: [{ ...core, ...buddy }] } });
  await click("Save changes");
  await screen.findByRole("button", view);
  expect(nth(api.sent("POST", `${path}/edit`), 0).body).toEqual({ ...target, ...labels, cloud_snapshots: true });
  await click(`Actions for ${core.name}`);
  await click("Edit printer");
  await click("Save changes");
  expect(nth(api.sent("POST", `${path}/edit`), 1).body).toEqual({ ...target, ...labels });
  expect(api.sent("POST", photo)).toEqual([]);
});

test.each([undefined, "true"])("a missing or malformed snapshot flag (%s) exposes no feature", async (flag) => {
  const { click } = open({ ...core, cloud_snapshots: flag });
  await click(`Actions for ${core.name}`);
  await click("Edit printer");
  expect(screen.queryByRole("checkbox", toggle)).toBeNull();
  expect(screen.queryByRole("button", view)).toBeNull();
});

test("a guest with a local printer does not get the owner's snapshot option", async () => {
  const { api } = open(linked, [local], guest);
  await screen.findByRole("article", { name: local.name });
  expect(api.sent("GET", path)).toEqual([]);
  expect(screen.queryByRole("button", view)).toBeNull();
});

test.each([
  [401, /no longer have access/],
  [403, /no longer have access/],
  [409, /changed or is busy/],
  [429, /Too many requests/],
  [502, /Snapshot unavailable/],
] as const)("HTTP %d discards the old photo and allows a manual retry only", async (status, message) => {
  const { api, click } = open();
  await click(view.name);
  const first = await photoUrl();
  api.route(`POST ${photo}`, { status, body: { message: "private upstream detail" } });
  await click("Refresh snapshot");
  expect((await screen.findByRole("alert")).textContent).toMatch(message);
  expect(resolveObjectURL(first)).toBeUndefined();
  expect(screen.queryByText(/private upstream detail/)).toBeNull();
  expect(screen.queryByRole("img", image)).toBeNull();
  expect(api.sent("POST", photo)).toHaveLength(2);
  api.route(`POST ${photo}`, picture(0));
  await click("Retry snapshot");
  await photoUrl();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("malformed or missing headers, unreadable photos and network errors never leave a broken picture", async () => {
  const { api, click } = open();
  const reply = picture(15);
  api.route(`POST ${photo}`, () => Promise.reject(new Error("private network error")));
  await click(view.name);
  expect((await screen.findByRole("alert")).textContent).toMatch(/Snapshot unavailable/);
  for (const headers of [
    { "Content-Type": "text/html" },
    { "X-Prusa-Captured-At": "unknown" },
    { "X-Prusa-Age-Seconds": "-3" },
    { "X-Prusa-Age-Seconds": "" },
  ]) {
    api.route(`POST ${photo}`, { ...reply, headers: { ...reply.headers, ...headers } });
    await click("Retry snapshot");
    expect((await screen.findByRole("alert")).textContent).toMatch(/Snapshot unavailable/);
    expect(screen.queryByRole("img", image)).toBeNull();
  }
  api.route(`POST ${photo}`, reply);
  await click("Retry snapshot");
  const url = await photoUrl();
  await act(async () => screen.getByRole("img", image).dispatchEvent(new Event("error")));
  expect(screen.getByRole("alert").textContent).toMatch(/Snapshot unavailable/);
  expect(resolveObjectURL(url)).toBeUndefined();
});

test.each(["close", "unmount", "pagehide"])(
  "%s aborts a pending private read and ignores a late result",
  async (stop) => {
    const { api, click, view: mounted } = open();
    const pending = Promise.withResolvers<ReturnType<typeof picture>>();
    let sent: RequestInit | undefined;
    api.route(`POST ${photo}`, (_, init) => {
      sent = init;
      return pending.promise;
    });
    await click(view.name);
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Loading snapshot…" }).disabled).toBe(true);
    expect(sent).toMatchObject({ cache: "no-store", credentials: "same-origin", redirect: "error" });
    expect(sent?.signal?.aborted).toBe(false);
    if (stop === "close") await click("Close snapshot");
    if (stop === "unmount") mounted.unmount();
    if (stop === "pagehide") await act(async () => window.dispatchEvent(new Event("pagehide")));
    expect(sent?.signal?.aborted).toBe(true);
    await act(async () => pending.resolve(picture(1)));
    expect(screen.queryByRole("img", image)).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  },
);

test.each([
  { revision: "new-revision" },
  { account_id: "new-account" },
  { id: "new-binding" },
  { cloud_snapshots: false },
  null,
])("a private list change clears a photo even if the local card keeps its ID: %j", async (change) => {
  const { api, click } = open(linked, [local]);
  await screen.findByText(/PrusaLink \+ Prusa Connect · synced/);
  await click(view.name);
  const url = await photoUrl();
  await click(`Actions for ${local.name}`);
  await click("Manage Prusa Connect");
  api.route(`POST ${path}/edit`, { status: 204 });
  api.route(`GET ${path}`, { body: { printers: change ? [{ ...linked, ...change }] : [] } });
  await click("Save changes");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(screen.getByRole("article", { name: local.name })).toBeTruthy();
  expect(screen.queryByRole("img", image)).toBeNull();
  expect(resolveObjectURL(url)).toBeUndefined();
  expect(Boolean(screen.queryByRole("button", view))).toBe(!!change && change.cloud_snapshots !== false);
  expect(api.sent("POST", photo)).toHaveLength(1);
});

test("Cameras offers a manual alternate under the local feed; collapse discards it", async () => {
  const { api, click } = open({ ...core, ...buddy });
  await screen.findByRole("button", view);
  await click("Cameras");
  await screen.findByText(/can't play the camera's video/);
  expect(api.sent("POST", photo)).toEqual([]);
  await click(view.name);
  const url = await photoUrl();
  await click(`Collapse camera, ${core.name}`);
  expect(resolveObjectURL(url)).toBeUndefined();
  expect(screen.queryByRole("img", image)).toBeNull();
  expect(screen.queryByRole("button", view)).toBeNull();
});
