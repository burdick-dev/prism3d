import { expect, test } from "bun:test";
import { type FleetView, fleetResults, initialFleetView, type PrintOrder } from "../fleet";
import { personalPrinter, snapshotCheck, snapshotTimeLeft } from "../fleet-printer";
import { fleetCounts, type PrinterModel } from "../printers";
import type { PrusaPrinter } from "../prusa-fleet";
import { printer } from "./fixtures";

const model: PrinterModel = {
  id: "prusa-core-one-l",
  name: "Prusa CORE One L",
  drawing: "enclosed",
  description: "Large enclosed CoreXY",
  brand: "Prusa",
  protocol: "prusalink",
};
const snapshot: PrusaPrinter = {
  id: "same-id",
  account_id: "account",
  revision: "revision",
  name: "Desk",
  location: null,
  connection: "Studio",
  model: "COREONEL",
  checked_at: "2026-11-25T18:00:00Z",
  online: true,
  state: "PRINTING",
};

test("a Connect model code shares catalog art and grouping but never acquires a local identity", () => {
  const local = printer({ id: snapshot.id, model });
  const cloud = personalPrinter(snapshot, [model]);
  expect(cloud.id).not.toBe(local.id);
  expect(cloud.model).toEqual({ ...model, protocol: "prusa-connect" });
  const results = fleetResults([local, cloud], { ...initialFleetView, groupBy: "model" });
  expect(results.groups.map((group) => group.label)).toEqual([model.name]);
  expect(results.groups[0]?.printers).toEqual([cloud, local]);
  for (const query of ["COREONEL", "core one L"]) {
    expect(fleetResults([cloud], { ...initialFleetView, query }).shown).toEqual([cloud]);
  }
  expect(personalPrinter(snapshot, null).model.name).toBe("COREONEL");
});

test("missing cloud estimates sort after known print times in either direction", () => {
  const local = printer({ job_state: "printing", remaining_seconds: 60, print_duration: 120 });
  const cloud = personalPrinter(snapshot, []);
  const orders: PrintOrder[] = ["longest", "shortest", "soonest", "latest"];
  for (const printOrder of orders) {
    const view: FleetView = { ...initialFleetView, status: "printing", printOrder };
    expect(fleetResults([cloud, local], view).shown).toEqual([local, cloud]);
  }
});

test("printing sort uses the snapshot time left but never infers a total duration", () => {
  const local = printer({ job_state: "printing", remaining_seconds: 1800, print_duration: 120 });
  const cloud = personalPrinter({ ...snapshot, telemetry: { time_remaining_seconds: 600 } }, []);
  const sorted = (printOrder: PrintOrder) =>
    fleetResults([cloud, local], { ...initialFleetView, status: "printing", printOrder }).shown;
  expect(sorted("soonest")).toEqual([cloud, local]);
  expect(sorted("latest")).toEqual([local, cloud]);
  expect(sorted("shortest")).toEqual([local, cloud]);
});

test("a disconnected snapshot overrides stale printing state, and an unknown state is not idle", () => {
  const offline = personalPrinter({ ...snapshot, online: false }, []);
  const unknown = personalPrinter({ ...snapshot, state: "BUSY" }, []);
  expect(unknown.reading.label).toBe("BUSY");
  expect(fleetCounts([offline, unknown])).toEqual({ attention: 0, printing: 0, idle: 0, offline: 1 });
  expect(fleetResults([unknown, offline], initialFleetView).shown).toEqual([offline, unknown]);
});

test("a never-synced cloud record cannot offer stale print estimates or temperatures", () => {
  const unsynced: PrusaPrinter = {
    ...snapshot,
    checked_at: null,
    telemetry: { time_remaining_seconds: 40, nozzle_temperature_c: 237, progress_percent: 90 },
  };
  const personal = personalPrinter(unsynced, []);
  expect(personal.reading.filter).toBe("offline");
  expect(personal.temperatures).toEqual([]);
  expect(personal.remaining).toBeNull();
  expect(snapshotCheck(unsynced)).toBe("Not synced yet");
  expect(snapshotTimeLeft(40)).toBe("<1 m left");
  expect(snapshotTimeLeft(3600)).toBe("1 h left");
});

test.each([
  ["PAUSED", "Paused", "attention"],
  ["ATTENTION", "Needs attention", "attention"],
  ["ERROR", "Error", "attention"],
  ["FAILED", "Failed", "attention"],
  ["STOPPED", "Stopped", "attention"],
  ["FINISHED", "Finished", "attention"],
  ["IDLE", "Idle", "idle"],
  ["Ready", "Ready", "idle"],
  ["offline", "Offline", "offline"],
])("classifies a %s snapshot consistently for counts and cards", (state, label, filter) => {
  const cloud = personalPrinter({ ...snapshot, state, online: null }, []);
  expect(cloud.reading).toMatchObject({ label, filter });
  expect(fleetCounts([cloud])).toMatchObject({ [filter]: 1 });
});
