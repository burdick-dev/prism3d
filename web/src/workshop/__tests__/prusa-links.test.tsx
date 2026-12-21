import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, render, screen, waitFor, within } from "../../__tests__/as-admin";
import { render as member } from "../../__tests__/as-member";
import { STREAM } from "../data/changes";
import { combineFleet } from "../data/prusa-links";
import { successfulPrinterList } from "../data/query";
import { WorkshopScreen } from "../screen";
import { coreOneModel, printer } from "./fixtures";
import { workshop } from "./workshop-api";

const path = "/api/printers/prusa-connect";
const local = printer({
  id: "4551948d-99a1-401f-8ace-98fc53279ff9",
  name: "Workshop Core",
  location: "Shop",
  model: coreOneModel,
  connection_revision: "4d5044e6-6358-4c53-a5a5-e9e14877f11f",
  job_state: "printing",
  job_progress: 0.38,
  job_name: "fixture.gcode",
});
const account = {
  account_id: "330a5bb7-3623-46b7-86d3-00cabc47f627",
  revision: "4aaabc51-5eb8-4445-91c9-980b1a1733df",
};
const cloud = {
  ...account,
  id: "9c6d9c80-1747-4479-97ab-1680407dfb63",
  local_id: local.id,
  local_revision: local.connection_revision,
  name: "Private name",
  location: "Private location",
  model: "COREONE",
  connection: "Personal account",
  state: "PRINTING",
  online: true,
  checked_at: "2026-12-20T12:00:00Z",
  telemetry: { progress_percent: 54 },
  can_manage_camera: true,
  camera: { id: "5d62ec87-ecac-4480-9776-ebec51845f67", kind: "rtsp" as const, shown: "rtsp://192.168.1.72/live" },
};

function open(mount = render) {
  const api = workshop([local]);
  const stream = api.stream(STREAM);
  api.route(`GET ${path}`, { body: { printers: [cloud] } });
  api.route(`POST ${path}/poll`, { status: 204 });
  const view = mount(<WorkshopScreen />);
  return { api, stream, view };
}

test("no association by name, stale connection, other protocol or mismatched ID", () => {
  for (const candidate of [
    { ...local, id: "different", name: cloud.name },
    { ...local, connection_revision: "replacement" },
    { ...local, model: { ...local.model, protocol: "moonraker" } },
  ]) {
    const { fleet, links } = combineFleet([candidate], [cloud], [coreOneModel]);
    expect(fleet).toHaveLength(2);
    expect(links.size).toBe(0);
  }
});

test("one card prefers local data and keeps the private camera and account out of shared state", async () => {
  const { stream } = open();
  await screen.findByText(/Prusa Connect on standby/);
  expect(screen.getByRole("button", { name: "All printers: 1" })).toBeTruthy();
  expect(screen.getByText("38%")).toBeTruthy();
  expect(screen.queryByText("54%")).toBeNull();
  expect(screen.getByRole("button", { name: "Camera on Workshop Core" })).toBeTruthy();
  expect(successfulPrinterList()).toEqual([local]);
  await act(async () => stream.send("printer", { ...local, status: "unavailable" }));
  expect(await screen.findByText(/Cloud monitoring only/)).toBeTruthy();
  expect(screen.getByText("54%")).toBeTruthy();
  expect(screen.queryByText("38%")).toBeNull();
  expect(screen.queryByRole("button", { name: /pause|stop|resume/i })).toBeNull();
  expect(screen.getByRole("heading", { name: local.name })).toBeTruthy();
  expect(screen.getByText(cloud.connection)).toBeTruthy();
  await act(async () => stream.send("printer", local));
  expect(await screen.findByText("38%")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
  expect(screen.queryByText(cloud.connection)).toBeNull();
  expect(successfulPrinterList()).toEqual([local]);
});

test("a local command always addresses the actual workshop printer, never the linked binding", async () => {
  const { api } = open();
  await screen.findByText(/Prusa Connect on standby/);
  const control = `/api/printers/${local.id}/controls`;
  api.route(`POST ${control}`, { status: 204 });
  await userEvent.setup().click(screen.getByRole("button", { name: "Pause" }));
  expect(api.sent("POST", control)[0].body).toMatchObject({ control: "pause" });
  expect(api.sent("POST", `${path}/refresh`)).toHaveLength(0);
});

test("the shared external spool stays with the local ID even using the private camera or cloud readings", async () => {
  const { api, stream } = open();
  const slot = "/api/filament/printer-slot";
  api.route(`GET ${slot}`, ({ query }) => {
    const params = new URLSearchParams(query);
    if (params.get("printer") !== local.id || params.get("holder") !== "external") return { status: 404 };
    return {
      body: {
        place: { code: "place-p", name: "Core External", position: null },
        spool: null,
        placed: { code: "RED01", material: "PLA", hex: "#FF0000", color_name: "Red", remaining_weight_grams: 520 },
      },
    };
  });
  await screen.findByText(/Prusa Connect on standby/);
  expect(await screen.findByRole("button", { name: /RED01/ })).toBeTruthy();
  await act(async () => stream.send("printer", { ...local, status: "unavailable" }));
  await screen.findByText(/Cloud monitoring only/);
  await userEvent.setup().click(await screen.findByRole("button", { name: /RED01/ }));
  expect(await screen.findByText(/Filament details are read-only/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Assign a different spool/ })).toBeNull();
  await act(async () => stream.send("removed", { id: local.id }));
  await screen.findByRole("heading", { name: cloud.name });
  expect(screen.queryByRole("heading", { name: "Filament" })).toBeNull();
  for (const { query } of api.sent("GET", slot)) expect(new URLSearchParams(query).get("printer")).toBe(local.id);
});

test("a Member can manage their cloud link but not the shared printer on either connection", async () => {
  const { stream } = open(member);
  const user = userEvent.setup();
  await screen.findByText(/Prusa Connect on standby/);
  for (const status of ["connected", "unavailable"]) {
    if (status === "unavailable") {
      await act(async () => stream.send("printer", { ...local, status }));
      await screen.findByText(/Cloud monitoring only/);
    }
    await user.click(screen.getByRole("button", { name: `Actions for ${local.name}` }));
    expect(screen.getByRole("button", { name: "Manage Prusa Connect" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Edit PrusaLink|Remove PrusaLink|Pause|Stop/ })).toBeNull();
    await user.keyboard("{Escape}");
  }
});

test("unlinking only the personal connection keeps the local session and removes the private camera", async () => {
  const { api } = open();
  const user = userEvent.setup();
  await screen.findByText(/Prusa Connect on standby/);
  await user.click(screen.getByRole("button", { name: `Actions for ${local.name}` }));
  await user.click(screen.getByRole("button", { name: "Manage Prusa Connect" }));
  const settings = within(screen.getByRole("dialog", { name: "Manage Prusa Connect" }));
  expect(settings.getByDisplayValue(cloud.name)).toBeTruthy();
  await user.click(settings.getByRole("button", { name: "Unlink Prusa Connect" }));
  api.route(`POST ${path}/remove`, { status: 204 });
  api.route(`GET ${path}`, { body: { printers: [] } });
  await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Unlink Prusa Connect" }));
  expect(api.sent("POST", `${path}/remove`)[0].body).toEqual({ ...account, id: cloud.id });
  expect(api.sent("DELETE", `/api/printers/${local.id}`)).toHaveLength(0);
  expect(screen.getByRole("heading", { name: local.name })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Camera on/ })).toBeNull();
  await user.click(screen.getByRole("button", { name: `Actions for ${local.name}` }));
  await user.click(screen.getByRole("button", { name: "Link Prusa Connect" }));
  expect(await screen.findByText(`Link Prusa Connect to ${local.name}`)).toBeTruthy();
});

test("one visible demand per account; a late result cannot restore a hidden visit", async () => {
  const { api, stream } = open();
  await screen.findByText(/Prusa Connect on standby/);
  const pending = Promise.withResolvers<{ status: number }>();
  api.route(`POST ${path}/poll`, () => pending.promise);
  const polls = () => api.sent("POST", `${path}/poll`).map(({ body }) => body);
  expect(polls()).toEqual([]);
  await act(async () => stream.send("printer", { ...local, status: "unavailable" }));
  await waitFor(() => expect(polls()).toEqual([account]), { timeout: 2200 });
  await act(async () => window.dispatchEvent(new Event("pagehide")));
  const reads = api.sent("GET", path).length;
  await act(async () => pending.resolve({ status: 204 }));
  expect(api.sent("GET", path)).toHaveLength(reads);
  expect(screen.queryByText(cloud.connection)).toBeNull();
});

test("a single demand updates two cloud printers and keeps stale readings marked during provider backoff", async () => {
  const api = workshop([]);
  const second = { ...cloud, id: "ac6a104b-e548-45db-a195-50a3b7ac1608", name: "Another", camera: undefined };
  const pair = [cloud, second].map(({ local_id, local_revision, ...printer }) => printer);
  api.route(`GET ${path}`, { body: { printers: pair } });
  api.route(`POST ${path}/poll`, () => {
    api.route(`GET ${path}`, { body: { printers: pair.map((printer) => ({ ...printer, stale: true })) } });
    return { status: 429 };
  });
  render(<WorkshopScreen />);
  await screen.findByText(/could not update/, {}, { timeout: 2200 });
  expect(screen.getAllByText(/Saved readings/)).toHaveLength(2);
  expect(api.sent("POST", `${path}/poll`).map(({ body }) => body)).toEqual([account]);
});

test("expired automatic check clears the private list without touching the workshop", async () => {
  const { api, stream } = open();
  await screen.findByText(/Prusa Connect on standby/);
  api.route(`POST ${path}/poll`, () => {
    api.route(`GET ${path}`, { status: 401 });
    return { status: 401 };
  });
  await act(async () => stream.send("printer", { ...local, status: "unavailable" }));
  expect(screen.getByText(cloud.connection)).toBeTruthy();
  await waitFor(
    () => {
      expect(api.sent("POST", `${path}/poll`)).toHaveLength(1);
      expect(screen.queryAllByText(cloud.connection).length).toBe(0);
    },
    { timeout: 2200 },
  );
  expect(screen.getByRole("heading", { name: local.name })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Camera on/ })).toBeNull();
});

test("the personal edit dialog opens a separate workshop review, then reloads both lists", async () => {
  const api = workshop([]);
  const user = userEvent.setup();
  api.route("GET /api/printer-models", { body: [coreOneModel] });
  api.route(`GET ${path}`, {
    body: { printers: [{ ...cloud, can_add_local: true, local_id: undefined, local_revision: undefined }] },
  });
  api.route(`POST ${path}/add-local`, () => {
    api.route("GET /api/printers", { body: [local] });
    api.route(`GET ${path}`, { body: { printers: [cloud] } });
    return { status: 201, body: { id: local.id } };
  });
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("button", { name: `Actions for ${cloud.name}` }));
  await user.click(screen.getByRole("button", { name: "Edit printer" }));
  await user.click(screen.getByRole("button", { name: "Add local connection" }));
  await user.type(screen.getByLabelText("Address"), "printer.local");
  await user.type(screen.getByLabelText("PrusaLink API key"), crypto.randomUUID());
  await user.type(screen.getByLabelText("Shared name"), local.name);
  await user.click(screen.getByRole("button", { name: "Review sharing" }));
  await user.click(screen.getByRole("checkbox", { name: "Share this printer with the workshop" }));
  await user.click(screen.getByRole("button", { name: "Connect and share" }));
  expect(await screen.findByText(/Prusa Connect on standby/)).toBeTruthy();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getAllByRole("article")).toHaveLength(1);
});
