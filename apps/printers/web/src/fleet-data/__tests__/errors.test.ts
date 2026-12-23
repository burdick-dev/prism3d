import { expect, test } from "bun:test";
import { noDetails } from "../details";
import {
  aboutCamera,
  aboutHeater,
  aboutSlot,
  aboutUnit,
  DOOR_OPEN,
  doorRaised,
  errorDetail,
  messageAbout,
  needsPerson,
  type PrinterError,
  panelError,
  printerMessages,
  RAN_OUT,
  ranOutSlot,
} from "../errors";
import type { Slot } from "../printers";
import { printer } from "./fixtures";

const error = (patch: Partial<PrinterError>): PrinterError => ({
  message: "printer.notice",
  category: "printer",
  level: "check",
  place: "printer",
  title: "Fixture notice",
  detail: "Follow the guidance on the printer.",
  ...patch,
});
const door = error({ message: DOOR_OPEN, place: "door", level: "check" });
const pausedDoor = { ...door, level: "act" } satisfies PrinterError;
const job = error({ message: "fixture.job", place: "job", level: "stop" });
const runout = error({
  message: RAN_OUT,
  place: "slot",
  level: "act",
  slot: { unit: 0, index: 2 },
  detail: "Load the same filament, then resume.",
});
const unit = error({ message: "fixture.unit", place: "unit", unit: 0 });
const heater = error({ message: "fixture.heater", place: "heater", heater: "bed", level: "stop" });
const cameraError = error({ message: "fixture.camera", place: "camera" });
const generic = error({});
const former: Slot = {
  index: 2,
  unit: 0,
  loaded: true,
  material: "PETG",
  color: "#1040AA",
  filament: { name: null, color_name: "Blue", id: null, nozzle_min: null, nozzle_max: null, k: null },
};

test("a check-only door warning is not a job panel; a paused door or a job fault is", () => {
  const checking = printer({ errors: [door] });
  expect(panelError(checking, "printing")).toBeNull();
  expect(doorRaised(checking)).toBe(true);
  expect(needsPerson(checking)).toBe(false);
  const stopped = printer({ errors: [heater, job, pausedDoor] });
  expect(panelError(stopped, "paused")).toBe(job);
  expect(panelError(stopped, "failed")).toBe(job);
  expect(panelError(stopped, "idle")).toBeNull();
  expect(panelError(stopped, "offline")).toBeNull();
  expect(panelError(printer({ errors: [pausedDoor] }), "paused")).toBe(pausedDoor);
  expect(needsPerson(stopped)).toBe(true);
  expect(doorRaised(printer())).toBe(false);
});

test("a runout names the exact AMS slot and never confuses it with the same index on an external spool", () => {
  const shared = printer({
    errors: [runout],
    slots: [{ ...former, external: true }, { ...former, unit: 1 }, former],
    details: { ...noDetails, units: [{ name: "AMS 1", humidity: null, temperature: null }] },
  });
  expect(ranOutSlot(shared)).toBe(former);
  expect(errorDetail(shared, runout)).toBe("AMS 1 · slot 2 · PETG Blue. Load the same filament, then resume.");
  expect(errorDetail(shared, job)).toBe(job.detail);
  expect(ranOutSlot({ ...shared, slots: [] })).toBeNull();
  expect(errorDetail({ ...shared, slots: [] }, runout)).toBe(runout.detail);
  expect(ranOutSlot(printer())).toBeNull();
});

test("local details own their notices only while the relevant surface is actually available", () => {
  const full = printer({
    errors: [job, runout, unit, heater, cameraError, generic],
    slots: [former],
    bed_temp: 61,
    camera: { kind: "mjpeg", shown: "Shared" },
    details: { ...noDetails, units: [{ name: "AMS 1", humidity: null, temperature: null }] },
  });
  expect(messageAbout(full, aboutSlot(0, 2))).toBe(runout);
  expect(messageAbout(full, aboutSlot(1, 2))).toBeNull();
  expect(messageAbout(full, aboutUnit(0))).toBe(unit);
  expect(messageAbout(full, aboutHeater("bed"))).toBe(heater);
  expect(messageAbout(full, aboutCamera)).toBe(cameraError);
  expect(printerMessages(full)).toEqual([generic]);
  expect(printerMessages(full, true)).toEqual([runout, unit, heater, generic]);
  const unreported = {
    ...full,
    slots: [{ ...former, loaded: false }],
    bed_temp: null,
    camera: null,
    details: noDetails,
  };
  expect(printerMessages(unreported)).toEqual([runout, unit, heater, cameraError, generic]);
  expect(printerMessages(printer())).toEqual([]);
});
