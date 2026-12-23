import { afterEach, expect, test } from "bun:test";
import { resolveObjectURL } from "node:buffer";
import { fireEvent, within } from "@testing-library/dom";
import { printerFixture } from "../../../fleet-data/__tests__/printer-fixture";
import { noDetails } from "../../../fleet-data/details";
import { personalPrinter } from "../../../fleet-data/fleet-printer";
import type { Printer } from "../../../fleet-data/printers";
import type { PrusaPrinter } from "../../../fleet-data/prusa-fleet";
import { combineFleet } from "../../../fleet-data/prusa-links";
import { API, cleanCardFixtures, member, mount, settle, status } from "./parity-fixture";

afterEach(cleanCardFixtures);

const source: PrusaPrinter = {
  id: "52038799-aa3a-45ca-ad08-125850ea35a2",
  account_id: "e025628b-35c3-48f5-aaf4-e13c8f2c9f7e",
  revision: "d3298caf-16ca-46af-9776-84d5e4e59dcd",
  name: "Private Core",
  connection: "Fixture account",
  model: "COREONE",
  location: "Loft",
  state: "PRINTING",
  online: true,
  checked_at: "2026-11-25T18:00:00Z",
  observed_at: "2026-11-25T18:00:00Z",
  cloud_snapshots: true,
  telemetry: {
    progress_percent: 46.5,
    time_remaining_seconds: 3900,
    estimated_end: "2026-11-25T19:05:00Z",
    firmware: "6.2.0",
    nozzle_diameter_mm: 0.4,
    nozzle_temperature_c: 214.6,
    bed_temperature_c: 54.2,
    bed_target_temperature_c: 60,
  },
};
const local = printerFixture({
  id: "4551948d-99a1-401f-8ace-98fc53279ff9",
  name: "Workshop Core",
  model: { id: "core", name: "CORE One", protocol: "prusalink", description: "", drawing: "enclosed" },
  connection_revision: "4d5044e6-6358-4c53-a5a5-e9e14877f11f",
  job_state: "printing",
  job_name: "fixture.gcode",
  job_started_at: Date.parse("2026-11-25T17:58:00Z") / 1_000,
  nozzle_temp: 216,
  bed_temp: 55,
  details: noDetails,
});
const binding = { ...source, local_id: local.id, local_revision: local.connection_revision };
const CHECKED = Date.parse("2026-11-25T18:00:00Z");
const MENU = "Actions for Workshop Core";
const PHOTO = { name: "Prusa Connect snapshot" };
const VIEW = "View snapshot";
const SYNCED = /^PrusaLink \+ Prusa Connect · synced\b/;

function paired(patch: Partial<Printer> = {}, privatePatch: Partial<PrusaPrinter> = {}, time = CHECKED + 1_000) {
  const { fleet, links } = combineFleet([{ ...local, ...patch }], [{ ...binding, ...privatePatch }], null, time);
  const [printer] = fleet;
  const link = printer && links.get(printer.id);
  if (!printer || !link) throw new Error("Expected matching connected-device fixture");
  return { printer, link };
}

const picture = () =>
  new Response(new Uint8Array([0xff, 0xd8, 0xff, 0xd9]), {
    headers: {
      "Content-Type": "image/jpeg",
      "X-Prusa-Captured-At": "2026-11-25T18:00:00Z",
      "X-Prusa-Age-Seconds": "5",
    },
  });

test("a saved private check displays its reported progress without treating it as a workshop control record", async () => {
  const view = mount(personalPrinter(source, null), { cloudAvailable: true }, member(null));
  const job = within(await view.screen.findByRole("region", { name: "Job" }));
  expect(job.getByRole("progressbar", { name: "Job progress", value: { now: 46.5 } })).not.toBeNull();
  expect(job.getByText("1 h 5 m left").textContent).toBe("1 h 5 m left");
  expect(job.getByRole("time").getAttribute("datetime")).toBe("2026-11-25T19:05:00Z");
  expect(view.screen.queryByRole("button", { name: "Pause" })).toBeNull();
});

test("Compact folds private facts while preserving the manual connection check", async () => {
  const view = mount(personalPrinter(source, null), { cloudAvailable: true, layout: "compact", expanded: false });
  const refresh = await view.screen.findByRole("button", { name: "Refresh" });
  expect(view.screen.queryByRole("region", { name: "Prusa Connect details" })).toBeNull();
  view.card.expanded = true;
  const facts = within(await view.screen.findByRole("region", { name: "Prusa Connect details" }));
  expect(facts.getAllByRole("definition").map((value) => value.textContent)).toEqual([
    "0.4 mm",
    "6.2.0",
    "Fixture account",
    "Loft",
    "Online",
  ]);
  expect(view.screen.getByRole("button", { name: "Refresh" })).toBe(refresh);
});

test("source details label the missing job and heater values without replacing local readings", async () => {
  const { printer, link } = paired({ job_progress: 0, bed_temp: 55 });
  const view = mount(printer, { link });
  await view.click(SYNCED);
  const panel = within(await view.screen.findByRole("dialog", { name: "Reading sources" }));
  expect(panel.getAllByRole("term").map((term) => term.textContent)).toEqual(["PrusaLink", "Prusa Connect"]);
  expect(panel.getAllByRole("definition").map((field) => field.textContent)).toEqual([
    "Printer status · Progress · Nozzle temperature · Bed temperature",
    "Time left · Est. finish · Bed target · Firmware 6.2.0 · Nozzle 0.4 mm",
  ]);
});

test("Escape closes the reading sources disclosure and restores focus to its trigger", async () => {
  const { printer, link } = paired();
  const view = mount(printer, { link });
  const trigger = await view.click(SYNCED);
  const panel = await view.screen.findByRole("dialog", { name: "Reading sources" });
  expect(view.doc.activeElement === panel).toBe(true);
  fireEvent.keyDown(panel, { key: "Escape" });
  await view.card.updateComplete;
  expect(view.screen.queryByRole("dialog", { name: "Reading sources" })).toBeNull();
  expect(view.doc.activeElement === trigger).toBe(true);
});

test("the reading sources Close button restores focus to its named Prusa connection", async () => {
  const { printer, link } = paired();
  const view = mount(printer, { link });
  const trigger = await view.click(SYNCED);
  const panel = within(await view.screen.findByRole("dialog", { name: "Reading sources" }));
  fireEvent.click(panel.getByRole("button", { name: "Close" }));
  await view.card.updateComplete;
  expect(view.screen.getByRole("button", { name: SYNCED, expanded: false })).toBe(trigger);
  expect(view.doc.activeElement === trigger).toBe(true);
});

test("pressing outside reading sources closes the dialog without taking focus from the other control", async () => {
  const { printer, link } = paired();
  const view = mount(printer, { link });
  await view.click(SYNCED);
  await view.screen.findByRole("dialog", { name: "Reading sources" });
  const next = view.screen.getByRole<HTMLButtonElement>("button", { name: "Hide details, Workshop Core" });
  next.focus();
  fireEvent.mouseDown(next);
  await view.card.updateComplete;
  expect(view.screen.queryByRole("dialog", { name: "Reading sources" })).toBeNull();
  expect(view.doc.activeElement === next).toBe(true);
});

test("a new private revision cannot inherit the previous reading sources dialog", async () => {
  const first = paired();
  const view = mount(first.printer, { link: first.link });
  await view.click(SYNCED);
  await view.screen.findByRole("dialog", { name: "Reading sources" });
  const next = paired({}, { revision: "other-revision" });
  view.card.printer = next.printer;
  view.card.link = next.link;
  await view.card.updateComplete;
  expect(view.screen.queryByRole("dialog", { name: "Reading sources" })).toBeNull();
  expect(view.screen.getByRole("button", { name: SYNCED, expanded: false })).not.toBeNull();
});

test("an expired private check drops the cloud estimates while retaining the last local job", async () => {
  const { printer, link } = paired({ status: "unavailable", offline_since: CHECKED / 1000 + 2 }, {}, CHECKED + 36_000);
  const view = mount(printer, { link });
  const job = within(await view.screen.findByRole("region", { name: "Job" }));
  expect(job.queryByRole("progressbar")).toBeNull();
  expect(job.getByText("fixture.gcode").getAttribute("title")).toBe("fixture.gcode");
});

test("an expired cloud sighting newer than the local sighting is historical, never live progress", async () => {
  const { printer, link } = paired(
    { status: "unavailable", offline_since: CHECKED / 1000 - 120 },
    {},
    CHECKED + 36_000,
  );
  const view = mount(printer, { link });
  const job = within(await view.screen.findByRole("region", { name: "Job" }));
  expect(job.queryByRole("progressbar")).toBeNull();
  expect(job.getByText("Offline").textContent).toBe("Offline");
  expect(job.getByText(/^Trying to reconnect · last seen /)).not.toBeNull();
});

test("a fresh cloud fallback reports estimated time without a fabricated finish and cannot pause the printer", async () => {
  const { printer, link } = paired(
    { status: "unavailable", offline_since: CHECKED / 1000 - 120 },
    { telemetry: { progress_percent: 46.5, time_remaining_seconds: 3900 } },
  );
  const view = mount(printer, { link });
  const pause = await view.screen.findByRole<HTMLButtonElement>("button", { name: "Pause" });
  expect(pause.disabled).toBe(true);
  const job = within(view.screen.getByRole("region", { name: "Job" }));
  expect(job.getByText("1 h 5 m left").textContent).toBe("1 h 5 m left");
  expect(job.queryByRole("time")).toBeNull();
});

test("reading sources credit a reported local target even when its temperature came from Prusa Connect", async () => {
  const { printer, link } = paired(
    { bed_temp: null, job_state: "standby", details: { ...noDetails, bed_target: 0 } },
    { state: "IDLE" },
  );
  const view = mount(printer, { link });
  await view.click(SYNCED);
  const panel = within(await view.screen.findByRole("dialog", { name: "Reading sources" }));
  const fields = panel.getAllByRole("definition").map((field) => field.textContent?.split(" · "));
  expect(fields[0]).toEqual(["Printer status", "Nozzle temperature", "Bed target"]);
  expect(fields[1]).toEqual(["Bed temperature", "Firmware 6.2.0", "Nozzle 0.4 mm"]);
});

test("a member can manage the linked private connection but cannot edit or remove workshop PrusaLink", async () => {
  const { printer, link } = paired();
  const view = mount(printer, { link, cloudAvailable: true }, member(null));
  await view.click(MENU);
  expect(view.screen.queryByRole("button", { name: "Edit PrusaLink" })).toBeNull();
  expect(view.screen.queryByRole("button", { name: "Remove PrusaLink" })).toBeNull();
  await view.click("Manage Prusa Connect");
  const privateDialog = within(await view.screen.findByRole("dialog", { name: "Manage Prusa Connect" }));
  expect(privateDialog.getByRole<HTMLInputElement>("textbox", { name: "Name" }).value).toBe("Private Core");
  fireEvent.click(privateDialog.getByRole("button", { name: "Cancel" }));
  await settle();
  expect(view.screen.queryByRole("dialog")).toBeNull();
  expect(view.doc.activeElement).toBe(view.screen.getByRole("button", { name: MENU }));
});

test("an unlinked shared PrusaLink opens linking with the shared ID under ingress", async () => {
  const view = mount(local, { cloudAvailable: true });
  const editor = view.observe("printer-editor-open");
  await view.click(MENU);
  const plate = view.screen.getByRole("link", { name: "Plate check" });
  expect(plate.getAttribute("href")).toBe(`/ingress/test/plate-check/${local.id}`);
  await view.click("Link Prusa Connect");
  expect(editor).toEqual([{ mode: "link", id: local.id }]);
});

test("both Add local connection entry points select the same private binding in the editor", async () => {
  const printer = personalPrinter({ ...source, can_add_local: true }, null);
  const view = mount(printer, { cloudAvailable: true });
  const editor = view.observe("printer-editor-open");
  await view.click("Actions for Private Core");
  await view.click("Add local connection");
  await view.click("Actions for Private Core");
  await view.click("Edit printer");
  const dialog = within(await view.screen.findByRole("dialog", { name: "Edit printer" }));
  fireEvent.click(dialog.getByRole("button", { name: "Add local connection" }));
  expect(editor).toEqual([
    { mode: "link", id: printer.id },
    { mode: "link", id: printer.id },
  ]);
});

test("a linked shared camera replaces the private still and revokes the previous URL", async () => {
  const { printer, link } = paired();
  const view = mount(printer, { link }, member(null), async (url) =>
    url === `${API}/prusa-connect/snapshot` ? picture() : status(404),
  );
  await view.click(VIEW);
  const image = await view.screen.findByRole<HTMLImageElement>("img", PHOTO);
  const url = image.src;
  expect(resolveObjectURL(url)?.type).toBe("image/jpeg");
  const replacement = paired({ camera: { kind: "mjpeg", shown: "Fixture shared camera" } });
  view.card.printer = replacement.printer;
  view.card.link = replacement.link;
  await view.screen.findByRole("button", { name: "Camera on Workshop Core" });
  expect(view.screen.queryByRole("button", { name: VIEW })).toBeNull();
  expect(resolveObjectURL(url)).toBeUndefined();
});

test("a snapshot-only camera row keeps the manual still and opens the full card without taking a photo", async () => {
  const printer = personalPrinter(source, null);
  const view = mount(printer, { layout: "cameras", mode: "tile", playback: "pause" });
  const actions = view.observe("printers-camera-action");
  await view.screen.findByRole("button", { name: VIEW });
  await view.click("Show full card, Private Core");
  expect(actions).toEqual([{ printerId: printer.id, action: "show-card" }]);
  expect(view.requests.filter(({ method }) => method === "POST")).toEqual([]);
});

test("collapsing a private Buddy3D camera tile discards its alternate Prusa Connect still", async () => {
  const printer = personalPrinter(
    {
      ...source,
      camera: {
        kind: "rtsp",
        shown: "Fixture Buddy3D",
        id: "11eb6e01-835e-4278-a780-595ded945860",
      },
    },
    null,
  );
  const view = mount(printer, { layout: "cameras", mode: "tile", playback: "pause" }, member(null), async (url) =>
    url === `${API}/prusa-connect/snapshot` ? picture() : status(404),
  );
  await view.click(VIEW);
  const url = (await view.screen.findByRole<HTMLImageElement>("img", PHOTO)).src;
  expect(resolveObjectURL(url)?.type).toBe("image/jpeg");
  view.card.mode = "row";
  await view.card.updateComplete;
  expect(resolveObjectURL(url)).toBeUndefined();
  expect(view.screen.queryByRole("button", { name: VIEW })).toBeNull();
});

test("the full card's camera toggle and Return target the current printer without issuing a command", async () => {
  const view = mount(printerFixture({ camera: { kind: "mjpeg", shown: "Fixture" } }), {
    layout: "cameras",
    mode: "card",
    playback: "pause",
    cameraOpen: true,
  });
  const actions = view.observe("printers-camera-action");
  const toggle = await view.click("Camera on Atlas");
  expect(toggle.getAttribute("aria-pressed")).toBe("false");
  await view.click("Return to camera, Atlas");
  expect(actions).toEqual([
    { printerId: "atlas", action: "toggle", waiting: true },
    { printerId: "atlas", action: "return" },
  ]);
  expect(view.requests.filter(({ method }) => method === "POST")).toEqual([]);
});
