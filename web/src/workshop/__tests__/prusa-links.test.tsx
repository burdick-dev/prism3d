import { expect, jest, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, render, screen, waitFor, within } from "../../__tests__/as-admin";
import { render as member } from "../../__tests__/as-member";
import { firstItems, nth } from "../../__tests__/items";
import { clockAt } from "../data/card-text";
import { STREAM } from "../data/changes";
import { noDetails } from "../data/details";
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
  get checked_at() {
    return new Date().toISOString();
  },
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
  await screen.findByText(/PrusaLink \+ Prusa Connect · synced/);
  expect(screen.getByRole("button", { name: "All printers: 1" })).toBeTruthy();
  expect(screen.getByText("38%")).toBeTruthy();
  expect(screen.queryByText("54%")).toBeNull();
  expect(screen.getByRole("button", { name: "Camera on Workshop Core" })).toBeTruthy();
  expect(successfulPrinterList()).toEqual([local]);
  await act(async () => stream.send("printer", { ...local, status: "unavailable" }));
  const fallback = await screen.findByRole("button", { name: /Prusa Connect only · synced/ });
  expect(screen.getByText(/controls are off/)).toBeTruthy();
  expect(fallback.getAttribute("data-state")).toBe("fallback");
  await userEvent.setup().click(fallback);
  expect(screen.getByText("Not answering")).toBeTruthy();
  expect(screen.getByText(/All current readings/)).toBeTruthy();
  expect(screen.getByText("54%")).toBeTruthy();
  expect(screen.queryByText("38%")).toBeNull();
  for (const name of ["Pause", "Stop"]) {
    expect(screen.getByRole<HTMLButtonElement>("button", { name }).disabled).toBe(true);
  }
  expect(screen.getByRole("heading", { name: local.name })).toBeTruthy();
  expect(screen.getByText(cloud.connection)).toBeTruthy();
  await act(async () => stream.send("printer", local));
  expect(await screen.findByText("38%")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
  expect(screen.queryByText(cloud.connection)).toBeNull();
  expect(successfulPrinterList()).toEqual([local]);
});

const readings = {
  firmware: "6.4.1",
  nozzle_diameter_mm: 0.6,
  progress_percent: 54,
  time_remaining_seconds: 1800,
  nozzle_temperature_c: 220,
  nozzle_target_temperature_c: 225,
  bed_temperature_c: 50,
  bed_target_temperature_c: 60,
};

function linkedCard(changes: Partial<typeof local>, snapshot = {}) {
  const shared = { ...local, ...changes };
  const api = workshop([shared]);
  const stream = api.stream(STREAM);
  const checked = new Date().toISOString();
  const personal = { ...cloud, checked_at: checked, observed_at: checked, telemetry: readings, ...snapshot };
  api.route(`GET ${path}`, { body: { printers: [personal] } });
  render(<WorkshopScreen />);
  return { api, stream, shared, personal };
}

test("a finished local print keeps the plate prompt, not an old cloud job or targets", async () => {
  const { shared } = linkedCard({
    job_state: "complete",
    job_name: null,
    job_progress: null,
    bed_temp: 35,
    toolheads: [{ label: "T1", temperature: 34, target: 0, active: false }],
  });
  await screen.findByText(/Firmware 6.4.1/);
  expect(screen.getByText(/0.6 mm/)).toBeTruthy();
  expect(screen.getByText("Finished")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Plate cleared" })).toBeTruthy();
  expect(screen.queryByText("Ready to print")).toBeNull();
  expect(screen.queryByText("54%")).toBeNull();
  expect(screen.queryByText(/30 m left|60°|225°/)).toBeNull();
  expect(successfulPrinterList()).toEqual([shared]);
});

test("Connect fills only missing values, identifies the source and never enters the local cache", async () => {
  const { shared, stream, personal } = linkedCard({
    job_started_at: Date.now() / 1000 - 300,
    job_progress: null,
    bed_temp: 52,
    toolheads: [{ label: "T1", temperature: 212, target: 0, active: false }],
  });
  const user = userEvent.setup();
  const sync = await screen.findByRole("button", { name: /PrusaLink \+ Prusa Connect · synced/ });
  expect(within(sync).getByText(clockAt(Date.parse(personal.checked_at) / 1000))).toBeTruthy();
  await user.click(sync);
  const panel = within(screen.getByRole("dialog", { name: "Reading sources" }));
  expect(panel.getByText(/Printer status · Nozzle temperature · Nozzle target · Bed temperature/)).toBeTruthy();
  expect(panel.getByText(/Progress · Time left · Bed target/)).toBeTruthy();
  await user.keyboard("{Escape}");
  expect(document.activeElement).toBe(sync);
  expect(screen.getByText("54%")).toBeTruthy();
  expect(screen.getByText("30 m left")).toBeTruthy();
  const bed = screen.getByRole("button", { name: /Bed.*52°.*60°/ });
  await user.click(bed);
  expect(screen.getByText("Target from Prusa Connect")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Set temperature" })).toBeNull();
  await user.click(bed);
  expect(screen.getByRole("button", { name: /Nozzle.*212°.*cooling/ })).toBeTruthy();
  expect(screen.queryByText("220°")).toBeNull();
  expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
  expect(successfulPrinterList()).toEqual([shared]);
  await act(async () =>
    stream.send("printer", {
      ...shared,
      job_progress: 0,
      remaining_seconds: 0,
      details: { ...noDetails, bed_target: 0 },
    }),
  );
  expect(screen.getByText("0%")).toBeTruthy();
  expect(screen.queryByText("30 m left")).toBeNull();
  expect(screen.getByRole("button", { name: /Bed.*52°.*cooling/ })).toBeTruthy();
  await user.click(sync);
  expect(screen.queryByText(/Progress · Time left · Bed target/)).toBeNull();
  expect(screen.getByText(/Printer status · Progress · Time left/)).toBeTruthy();
  await act(async () => window.dispatchEvent(new Event("pagehide")));
  expect(screen.queryByText(/Firmware 6.4.1/)).toBeNull();
  expect(screen.getByText("0%")).toBeTruthy();
});

test("a missing local temperature appears read-only with its local target, not a new heater control", async () => {
  linkedCard(
    {
      job_state: "standby",
      bed_temp: null,
      details: { ...noDetails, bed_target: 0 },
      toolheads: [{ label: "T1", temperature: 40, target: null, active: false }],
    },
    { state: "IDLE" },
  );
  await screen.findByText(/PrusaLink \+ Prusa Connect · synced/);
  expect(screen.getByText("50°")).toBeTruthy();
  expect(screen.getByText("cooling")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Bed.*50°/ })).toBeNull();
  expect(screen.getByRole("button", { name: /Nozzle.*40°.*225°/ })).toBeTruthy();
  expect(screen.queryByText("54%")).toBeNull();
  await userEvent.setup().click(screen.getByRole("button", { name: /PrusaLink \+ Prusa Connect/ }));
  expect(screen.getByText("Printer status · Nozzle temperature · Bed target")).toBeTruthy();
  expect(screen.getByText(/Bed temperature · Nozzle target/)).toBeTruthy();
});

test.each([{ stale: true }, { online: false }, { checked_at: "2020-01-01T00:00:00Z" }])(
  "ignore stale or offline Connect values %j",
  async (snapshot) => {
    const { personal } = linkedCard(
      { job_started_at: Date.now() / 1000 - 60, job_progress: null, bed_temp: 50 },
      snapshot,
    );
    const pill = await screen.findByRole("button", { name: /PrusaLink · Prusa Connect last synced/ });
    expect(within(pill).getByText(clockAt(Date.parse(personal.checked_at) / 1000))).toBeTruthy();
    expect(screen.getByText("target not reported")).toBeTruthy();
    expect(screen.getByText("finish time not reported")).toBeTruthy();
    expect(screen.queryByText(/54%|30 m left|220°|Firmware 6.4.1/)).toBeNull();
  },
);

test("a linked printer without a successful check has no sync time or Connect readings", async () => {
  linkedCard({ job_progress: null }, { checked_at: null });
  const sync = await screen.findByRole("button", { name: "PrusaLink · Prusa Connect not synced yet" });
  expect(sync.textContent).toBe("PrusaLink · Prusa Connect not synced yet");
  expect(screen.queryByText(/54%|Firmware 6.4.1/)).toBeNull();
  await userEvent.setup().click(sync);
  expect(screen.getByText("No current readings")).toBeTruthy();
});

test.each([
  ["printing", "PRINTING", 30],
  ["paused", "PAUSED", 60],
  ["standby", "IDLE", 300],
] as const)("live %s fields expire independently of hardware", (job_state, state, seconds) => {
  const now = Date.now();
  const shared = { ...local, job_state, job_started_at: now / 1000 - 120 };
  const checked = new Date(now).toISOString();
  const snapshot = { ...cloud, state, checked_at: checked, observed_at: checked, telemetry: readings };
  const at = (ms: number) => combineFleet([shared], [snapshot], null, now + ms);
  const before = at(seconds * 1000 - 1);
  expect(before.expires).toBe(now + seconds * 1000);
  expect(nth([...before.links.values()], 0).extra?.targets.get("Bed")).toBe(60);
  const expired = at(seconds * 1000);
  const [link] = firstItems([...expired.links.values()], 1);
  expect(link.fresh).toBe(false);
  expect(link.extra?.targets.size).toBe(0);
  expect(link.extra?.hardware).toEqual(["Firmware 6.4.1", "Nozzle 0.6 mm"]);
  expect(expired.expires).toBe(now + 86_400_000);
  expect(nth([...at(86_400_000).links.values()], 0).extra).toBeUndefined();
});

test("an unchanged mounted fleet drops expired live readings but keeps hardware without a refresh", async () => {
  jest.useFakeTimers();
  try {
    const checked = new Date(Date.now() - 29_000).toISOString();
    const { api } = linkedCard(
      { job_started_at: Date.now() / 1000 - 300, job_progress: null, bed_temp: 52 },
      { checked_at: checked, observed_at: checked },
    );
    await screen.findByText("54%");
    expect(screen.getByText("30 m left")).toBeTruthy();
    await act(async () => jest.advanceTimersByTime(1100));
    expect(screen.getByText(/Prusa Connect last synced/)).toBeTruthy();
    expect(screen.queryByText(/54%|30 m left|60°/)).toBeNull();
    expect(screen.getByText(/Firmware 6.4.1/)).toBeTruthy();
    expect(api.sent("GET", path)).toHaveLength(1);
    expect(api.sent("POST", `${path}/poll`)).toHaveLength(0);
  } finally {
    jest.useRealTimers();
  }
});

test("a paused fallback keeps Resume disabled and expires after one minute", async () => {
  const checked = new Date(Date.now() - 40_000).toISOString();
  const { shared, personal } = linkedCard({ status: "unavailable" }, { checked_at: checked, state: "PAUSED" });
  await screen.findByText(/Prusa Connect only · synced/);
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Resume" }).disabled).toBe(true);
  const { fleet } = combineFleet([shared], [personal], null, Date.parse(checked) + 60_000);
  expect(fleet[0]).toMatchObject({ reading: { tone: "offline" }, progress: null, remaining: null });
});

test("when both connections are stale, the newer cloud sighting is historical, not a live job", async () => {
  const now = Date.now();
  const checked = now - 90_000;
  linkedCard(
    { status: "unavailable", offline_since: now / 1000 - 600 },
    { checked_at: new Date(checked).toISOString() },
  );
  await screen.findByText(/Prusa Connect last synced/);
  expect(screen.getByText(`Trying to reconnect · last seen ${clockAt(checked / 1000)}`)).toBeTruthy();
  expect(screen.getByText(`50° at ${clockAt(checked / 1000)}`)).toBeTruthy();
  expect(screen.queryByText(/54%|30 m left|Firmware 6.4.1/)).toBeNull();
  expect(screen.getByRole("button", { name: "Offline: 1" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Camera on Workshop Core" })).toBeTruthy();
});

test("a previous Connect check cannot override newer local evidence on disconnect", async () => {
  const now = Date.now();
  linkedCard(
    { status: "unavailable", offline_since: now / 1000 - 3, bed_temp: 43 },
    { checked_at: new Date(now - 12_000).toISOString() },
  );
  await screen.findByText(/Prusa Connect last synced/);
  expect(screen.getByText(`43° at ${clockAt(now / 1000 - 3)}`)).toBeTruthy();
  expect(screen.getByText("Was printing · 38%")).toBeTruthy();
  expect(screen.queryByText(/54%|30 m left/)).toBeNull();
});

test.each([undefined, null, "invalid", "earlier"])(
  "a late save without current job evidence (%s) supplies hardware only",
  async (evidence) => {
    const observed_at = evidence === "earlier" ? new Date(Date.now() - 5000).toISOString() : evidence;
    const { shared, personal } = linkedCard(
      { job_started_at: Date.now() / 1000 - 2, job_progress: null },
      { observed_at },
    );
    await screen.findByText(/Firmware 6.4.1/);
    expect(screen.queryByText(/54%|30 m left|220°/)).toBeNull();
    expect(combineFleet([shared], [personal], null).fleet[0]).toMatchObject({
      job_progress: null,
      remaining_seconds: null,
    });
  },
);

test("a matching print can use a Connect finish time without inventing remaining seconds", async () => {
  const finish = new Date(Date.now() + 1_800_000).toISOString();
  const { stream, shared } = linkedCard(
    { job_started_at: Date.now() / 1000 - 300, remaining_seconds: null },
    { telemetry: { estimated_end: finish, bed_target_temperature_c: 0 } },
  );
  await screen.findByText(/Est. finish/);
  expect(
    screen.getByText(
      new Date(finish).toLocaleString(undefined, {
        month: "short",
        day: "numeric",
        hour: "numeric",
        minute: "2-digit",
      }),
    ),
  ).toBeTruthy();
  expect(screen.getByText("38%")).toBeTruthy();
  expect(screen.queryByText(/m left/)).toBeNull();
  await act(async () => stream.send("printer", { ...shared, job_state: "paused" }));
  expect(screen.queryByText(/Est. finish/)).toBeNull();
});

test("when only the target is reported by Connect, local zeroes still win", async () => {
  const { stream, shared } = linkedCard(
    { job_state: "standby", bed_temp: 35, nozzle_temp: 34 },
    { state: "READY", telemetry: { bed_target_temperature_c: 0, nozzle_target_temperature_c: 0 } },
  );
  const sync = await screen.findByRole("button", { name: /PrusaLink \+ Prusa Connect · synced/ });
  await userEvent.setup().click(sync);
  expect(screen.getByText("Bed target · Nozzle target")).toBeTruthy();
  expect(screen.getAllByText("off")).toHaveLength(2);
  await act(async () => stream.send("printer", { ...shared, details: { ...noDetails, bed_target: 0 } }));
  expect(screen.getByText("Nozzle target")).toBeTruthy();
  expect(screen.getAllByText("off")).toHaveLength(2);
});

test("a server-requested supplement can refresh while local controls remain available", async () => {
  const { api, personal } = linkedCard(
    { job_started_at: Date.now() / 1000 - 120, job_progress: null },
    { stale: true, supplement_due: true },
  );
  api.route(`POST ${path}/poll`, () => {
    api.route(`GET ${path}`, { body: { printers: [{ ...personal, stale: false, supplement_due: false }] } });
    return { status: 204 };
  });
  await screen.findByText(/Prusa Connect last synced/);
  await screen.findByText(/Firmware 6.4.1/, {}, { timeout: 2200 });
  expect(screen.getByText("54%")).toBeTruthy();
  expect(api.sent("POST", `${path}/poll`).map((p) => p.body)).toEqual([account]);
  expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
});

test("a local command always addresses the actual workshop printer, never the linked binding", async () => {
  const { api } = open();
  await screen.findByText(/PrusaLink \+ Prusa Connect · synced/);
  const control = `/api/printers/${local.id}/controls`;
  api.route(`POST ${control}`, { status: 204 });
  await userEvent.setup().click(screen.getByRole("button", { name: "Pause" }));
  expect(nth(api.sent("POST", control), 0).body).toMatchObject({ control: "pause" });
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
  await screen.findByText(/PrusaLink \+ Prusa Connect · synced/);
  expect(await screen.findByRole("button", { name: /RED01/ })).toBeTruthy();
  await act(async () => stream.send("printer", { ...local, status: "unavailable" }));
  await screen.findByText(/Prusa Connect only · synced/);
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
  await screen.findByText(/PrusaLink \+ Prusa Connect · synced/);
  for (const status of ["connected", "unavailable"]) {
    if (status === "unavailable") {
      await act(async () => stream.send("printer", { ...local, status }));
      await screen.findByText(/Prusa Connect only · synced/);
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
  await screen.findByText(/PrusaLink \+ Prusa Connect · synced/);
  await user.click(screen.getByRole("button", { name: `Actions for ${local.name}` }));
  await user.click(screen.getByRole("button", { name: "Manage Prusa Connect" }));
  const settings = within(screen.getByRole("dialog", { name: "Manage Prusa Connect" }));
  expect(settings.getByDisplayValue(cloud.name)).toBeTruthy();
  await user.click(settings.getByRole("button", { name: "Unlink Prusa Connect" }));
  api.route(`POST ${path}/remove`, { status: 204 });
  api.route(`GET ${path}`, { body: { printers: [] } });
  await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Unlink Prusa Connect" }));
  expect(nth(api.sent("POST", `${path}/remove`), 0).body).toEqual({ ...account, id: cloud.id });
  expect(api.sent("DELETE", `/api/printers/${local.id}`)).toHaveLength(0);
  expect(screen.getByRole("heading", { name: local.name })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Camera on/ })).toBeNull();
  await user.click(screen.getByRole("button", { name: `Actions for ${local.name}` }));
  await user.click(screen.getByRole("button", { name: "Link Prusa Connect" }));
  expect(await screen.findByText(`Link Prusa Connect to ${local.name}`)).toBeTruthy();
});

test("one visible demand per account; a late result cannot restore a hidden visit", async () => {
  const { api, stream } = open();
  await screen.findByText(/PrusaLink \+ Prusa Connect · synced/);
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
  await screen.findByText(/PrusaLink \+ Prusa Connect · synced/);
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
  expect(await screen.findByText(/PrusaLink \+ Prusa Connect · synced/)).toBeTruthy();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getAllByRole("article")).toHaveLength(1);
});
