import { expect, test } from "bun:test";
import { noDetails } from "../details";
import type { Printer } from "../printers";
import type { PrusaPrinter } from "../prusa-fleet";
import { combineFleet, snapshotSource } from "../prusa-links";
import { coreOneModel } from "./fixtures";
import { buddy, checked, cloud, local, stamp, toolhead } from "./prusa-fixture";

function pair(shared: Printer = local, snapshot: PrusaPrinter = cloud, now = checked) {
  const joined = combineFleet([shared], [snapshot], [coreOneModel], now);
  const [row] = joined.fleet;
  const link = row && joined.links.get(row.id);
  if (!link || !row) throw new Error("Expected a verified PrusaLink and Prusa Connect pair");
  return { ...joined, row, link };
}

test.each([
  { ...local, id: "different", name: cloud.name },
  { ...local, connection_revision: "replacement" },
  { ...local, model: { ...local.model, protocol: "moonraker" } },
])("only the exact server association and connection version can pair a local printer: %#", (candidate) => {
  const { fleet, links } = combineFleet([candidate], [cloud], null, checked);
  expect(links.size).toBe(0);
  expect(fleet.map(({ name }) => name)).toEqual([candidate.name, cloud.name]);
});

test("a private Buddy override gets its own viewer identity without replacing the local command target", () => {
  const shared: Printer = { ...local, job_progress: 0.38, camera: { kind: "mjpeg", shown: "Shared" } };
  const snapshot = { ...cloud, camera: buddy, can_manage_camera: true };
  const { fleet, row, link, links } = pair(shared, snapshot);
  expect(fleet).toHaveLength(1);
  expect(row).toMatchObject({
    name: shared.name,
    location: shared.location,
    job_progress: 0.38,
    camera: { kind: "rtsp", buddy: { printerId: cloud.id, cameraId: buddy.id } },
  });
  expect(row.id).not.toBe(shared.id);
  expect(link.local).toBe(shared);
  expect(shared.camera).toEqual({ kind: "mjpeg", shown: "Shared" });
  expect(snapshotSource(row, links)).toBeUndefined();
  expect(pair(shared).row.id).toBe(shared.id);
});

test("a private still waits for the linked local camera configuration; it remains available without shared video", () => {
  const pending = combineFleet(null, [cloud], null, checked);
  const [linked] = pending.fleet;
  if (!linked) throw new Error("Expected the pending private link");
  expect(snapshotSource(linked, pending.links)).toBeUndefined();
  const standalone: PrusaPrinter = {
    id: cloud.id,
    account_id: cloud.account_id,
    revision: cloud.revision,
    name: "Own printer",
    location: null,
    connection: "Private",
    model: null,
    state: null,
    online: null,
    checked_at: stamp(),
    cloud_snapshots: true,
  };
  const [privateRow] = combineFleet(null, [standalone], null, checked).fleet;
  if (!privateRow) throw new Error("Expected a standalone private printer");
  expect(snapshotSource(privateRow)).toBe(standalone);

  for (const status of ["connected", "unavailable"]) {
    const { row, links } = pair({ ...local, status }, { ...cloud, camera: buddy, can_manage_camera: true });
    expect(snapshotSource(row, links)?.id).toBe(cloud.id);
    const sharedCamera: Printer = { ...local, status, camera: { kind: "mjpeg", shown: "Shared" } };
    const withVideo = pair(sharedCamera);
    expect(snapshotSource(withVideo.row, withVideo.links)).toBeUndefined();
  }
  const disabled = pair(local, { ...cloud, cloud_snapshots: false });
  expect(snapshotSource(disabled.row, disabled.links)).toBeUndefined();
});

test.each([
  ["printing", "PRINTING", 30],
  ["paused", "PAUSED", 60],
  ["standby", "IDLE", 300],
] as const)("a local %s link expires live fields independently of hardware", (job_state, state, seconds) => {
  const now = checked + seconds * 1000;
  const shared = { ...local, job_state };
  const snapshot = { ...cloud, state };
  const before = pair(shared, snapshot, now - 1);
  expect(before.expires).toBe(now);
  expect(before.link.extra?.targets.get("Bed")).toBe(60);
  const expired = pair(shared, snapshot, now);
  expect(expired.link.fresh).toBe(false);
  expect(expired.link.extra?.targets.size).toBe(0);
  expect(expired.link.extra?.hardware).toEqual(["Firmware 6.4.1", "Nozzle 0.6 mm"]);
  expect(expired.expires).toBe(checked + 86_400_000);
  expect(pair(shared, snapshot, checked + 86_400_000).link.extra).toBeUndefined();
});

test.each([
  ["PRINTING", 30, 54],
  ["PAUSED", 60, 54],
  ["IDLE", 300, null],
] as const)(
  "available cloud %s can lead an offline local card only within its live deadline",
  (state, seconds, progress) => {
    const shared = { ...local, status: "unavailable" };
    const snapshot = { ...cloud, state };
    const live = pair(shared, snapshot, checked + seconds * 1000 - 1);
    expect(live.row).toMatchObject({ id: local.id, name: local.name, model: local.model, progress });
    const expired = pair(shared, snapshot, checked + seconds * 1000);
    expect(expired.row).toMatchObject({
      reading: { tone: "offline" },
      temperatures: [],
      progress: null,
      remaining: null,
      estimatedEnd: null,
    });
    expect(expired.link.lastCloud).toBe(checked / 1000);
  },
);

test.each([
  [{ checked_at: null }, undefined],
  [{ checked_at: stamp(1) }, undefined],
  [{ checked_at: stamp(-12) }, undefined],
  [{ online: false }, undefined],
  [{ state: "OFFLINE" }, undefined],
  [{ stale: true }, checked / 1000],
] satisfies [Partial<PrusaPrinter>, number | undefined][])(
  "unconfirmed, stale or older Connect status remains historical: %#",
  (snapshot, lastCloud) => {
    const fallback = pair(
      { ...local, status: "unavailable", offline_since: checked / 1000 - 3 },
      { ...cloud, ...snapshot },
    );
    expect(fallback.link).toMatchObject({ lastCloud, fresh: false });
    expect(fallback.row).toMatchObject({ reading: { tone: "offline" }, progress: null });
  },
);

test("current data fills gaps without changing the saved workshop record or replacing local zeroes", () => {
  const shared = { ...local, bed_temp: 52, toolheads: [toolhead()] };
  const { link, row } = pair(shared);
  expect(row).toMatchObject({ job_progress: 0.54, remaining_seconds: 1800, bed_temp: 52 });
  expect(link.extra).toMatchObject({
    fields: ["Progress", "Time left", "Est. finish", "Bed target"],
    missing: [],
    targets: new Map([["Bed", 60]]),
  });
  expect(shared.job_progress).toBeNull();
  expect(shared.remaining_seconds).toBeNull();
  const withZeroes = pair({
    ...shared,
    job_progress: 0,
    remaining_seconds: 0,
    details: { ...noDetails, bed_target: 0 },
  });
  expect(withZeroes.row).toMatchObject({ job_progress: 0, remaining_seconds: 0 });
  expect(withZeroes.link.extra?.fields).toEqual([]);
});

test("a missing temperature takes its local target and does not replace a known nozzle diameter", () => {
  const shared = {
    ...local,
    job_state: "standby",
    details: { ...noDetails, bed_target: 0 },
    toolheads: [{ ...toolhead({ diameter: 0.4 }), target: null }],
  };
  const { link } = pair(shared, { ...cloud, state: "IDLE" });
  expect(link.extra).toMatchObject({
    fields: ["Bed temperature", "Nozzle target"],
    missing: [{ label: "Bed", value: 50, target: 0 }],
    targets: new Map([["Nozzle", 225]]),
    hardware: ["Firmware 6.4.1"],
  });
});

test.each([
  { observed_at: null },
  { observed_at: "invalid" },
  { observed_at: stamp(3) },
  { observed_at: stamp(-301) },
  { observed_at: stamp(-1), state: "IDLE" },
])("inconsistent or missing job evidence supplies hardware only: %#", (snapshot) => {
  const { link } = pair(local, { ...cloud, ...snapshot });
  expect(link.extra?.hardware).toEqual(["Firmware 6.4.1", "Nozzle 0.6 mm"]);
  expect(link.extra?.fields).toEqual([]);
});

test("a newer local job boundary excludes old targets even when Connect's check was saved later", () => {
  const boundaries: Partial<Printer>[] = [
    { job_started_at: null },
    { resumed_at: checked / 1000 },
    { job_state: "paused", paused_at: checked / 1000 },
    { job_state: "complete", job_ended_at: checked / 1000 },
  ];
  for (const shared of boundaries) {
    const state = shared.job_state === "paused" ? "PAUSED" : shared.job_state === "complete" ? "FINISHED" : "PRINTING";
    expect(pair({ ...local, ...shared }, { ...cloud, state }).link.extra?.fields).toEqual([]);
  }
});

test("finish time can be shown without an invented countdown or picking one nozzle on a toolchanger", () => {
  const snapshot = {
    ...cloud,
    telemetry: { estimated_end: stamp(1800), nozzle_diameter_mm: 0.6, nozzle_target_temperature_c: 215 },
  };
  const shared = { ...local, toolheads: [toolhead(), { ...toolhead(), label: "T2" }], job_progress: 0.38 };
  const { link, row } = pair(shared, snapshot);
  expect(link.extra?.fields).toEqual(["Est. finish"]);
  expect(link.extra?.estimatedEnd).toBe("2026-12-08T20:10:00.000Z");
  expect(row).toMatchObject({ remaining_seconds: null, job_progress: 0.38 });
  const snapshotWithoutEstimate = { ...snapshot, telemetry: null };
  expect(pair(shared, snapshotWithoutEstimate).link.extra).toBeUndefined();
});
