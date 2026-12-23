import { expect, test } from "bun:test";
import { noDetails } from "../details";
import type { Printer } from "../printers";
import { eventValue, isPrinter, isPrinterModel } from "../wire";
import { printer, u1Model } from "./fixtures";
import { toolhead } from "./prusa-fixture";

const camera = {
  kind: "webrtc",
  shown: "Toolhead",
  orientation: {
    rotation: 90,
    flip_horizontal: true,
    flip_vertical: false,
    aspect_ratio: null,
    revision: "fixture:0",
  },
} satisfies NonNullable<Printer["camera"]>;
const pickers = {
  source: "auto",
  revision: "fixture-picker",
  automatic: "main",
  cameras: [{ uid: "main", name: "Toolhead", service: "webrtc", enabled: true, kind: "webrtc", mjpeg_fallback: true }],
} satisfies NonNullable<Printer["camera_choices"]>;
const config = {
  custom: true,
  kind: "snapshot",
  snapshot: "http://camera.fixture.test",
  auto_snapshot: true,
} satisfies NonNullable<Printer["camera_config"]>;
const shownError = {
  message: "filament.ran_out",
  category: "filament",
  title: "Filament ran out",
  detail: "Check the loaded spool.",
  place: "slot",
  level: "act",
  code: "fixture-code",
  slot: { unit: 0, index: 1 },
} satisfies NonNullable<Printer["errors"]>[number];
const slot = {
  index: 1,
  loaded: true,
  material: "PLA",
  color: "#0010AE",
  unit: 0,
  remaining: 76,
  tag: { kind: "bambu_rfid", value: "fixture" },
  filament: {
    name: null,
    color_name: null,
    id: null,
    nozzle_min: null,
    nozzle_max: null,
    k: 0.02,
    brand: null,
    bed_min: null,
    bed_max: null,
    density: null,
    cataloged: false,
  },
};
const nozzle = toolhead({ filament_id: "fixture-material" });
const details = {
  ...noDetails,
  fans: [{ label: "Part", percent: 25, id: "part" }],
  nozzles: [{ label: "T1", diameter: 0.4, active: false, color: null, status: "docked", info: nozzle.nozzle }],
  units: [{ name: "AMS 1", id: 0, humidity: 33, temperature: null }],
  motion: { homed: "xyz", can_extrude: false, extrude_from: 170, steps: [1, 10] },
  air_duct: { mode: 0, modes: [0, 1] },
};
const complete = printer({
  toolheads: [nozzle],
  slots: [slot],
  camera,
  camera_choices: pickers,
  camera_config: config,
  details,
  errors: [shownError],
});

test("a server-shaped fleet row can supply readings, repair notices, discovery choices, and manual camera configuration", () => {
  expect(isPrinter(complete)).toBe(true);
  expect(
    isPrinter({ ...complete, camera_choices: { ...pickers, cameras: [{ ...pickers.cameras[0], kind: null }] } }),
  ).toBe(true);
  // An unsupported discovered HLS source is a valid report, not a broken fleet row.
  expect(
    isPrinter({
      ...complete,
      camera_choices: { ...pickers, cameras: [{ ...pickers.cameras[0], kind: "unsupported" }] },
    }),
  ).toBe(true);
  expect(isPrinter({ ...complete, camera: null, slots: null, errors: [], overlay_revision: undefined })).toBe(true);
});

test.each([
  null,
  { ...complete, toolheads: [null] },
  { ...complete, toolheads: [{ ...nozzle, nozzle: "0.4 mm" }] },
  { ...complete, toolheads: [{ ...nozzle, nozzle: { ...nozzle.nozzle, diameter: "0.4" } }] },
  { ...complete, slots: [null] },
  { ...complete, slots: [{ ...slot, filament: null }] },
  { ...complete, slots: [{ ...slot, filament: { ...slot.filament, k: "0.02" } }] },
  { ...complete, slots: [{ ...slot, tag: { kind: "bambu_rfid", value: 1234 } }] },
  { ...complete, details: null },
  { ...complete, details: { ...details, fans: null } },
  { ...complete, details: { ...details, fans: [null] } },
  { ...complete, details: { ...details, fans: [{ label: "Part", percent: "25" }] } },
  { ...complete, details: { ...details, nozzles: [null] } },
  { ...complete, details: { ...details, units: [1] } },
  { ...complete, details: { ...details, motion: { ...details.motion, steps: null } } },
  { ...complete, details: { ...details, air_duct: { ...details.air_duct, modes: {} } } },
  { ...complete, errors: [null] },
  { ...complete, errors: [{ ...shownError, slot: { unit: 0, index: "1" } }] },
  { ...complete, errors: [{ ...shownError, level: "urgent" }] },
  { ...complete, camera: { ...camera, orientation: { ...camera.orientation, rotation: 45 } } },
  { ...complete, camera_config: { ...config, custom: "true" } },
  { ...complete, camera_choices: { ...pickers, cameras: null } },
  { ...complete, camera_choices: { ...pickers, cameras: [null] } },
  { ...complete, overlay_revision: [1] },
])("a malformed nested fleet value is rejected before a card or editor can consume it: %#", (value) => {
  expect(isPrinter(value)).toBe(false);
});

test("model decoding accepts nullable brands without inferring or accepting unknown drawing variants", () => {
  expect(isPrinterModel({ ...u1Model, brand: null, drawing: "open-toolchanger" })).toBe(true);
  expect(isPrinterModel(null)).toBe(false);
  expect(isPrinterModel({ ...u1Model, drawing: "unsupported" })).toBe(false);
});

test("SSE decoding does not admit a non-string payload or truncated JSON", () => {
  expect(eventValue(new MessageEvent("printer", { data: { id: "fixture" } }))).toBeUndefined();
  expect(eventValue(new MessageEvent("printer", { data: "[" }))).toBeUndefined();
  expect(eventValue(new MessageEvent("removed", { data: '{"id":"fixture"}' }))).toEqual({ id: "fixture" });
});
