import { noDetails } from "../details";
import type { Printer } from "../printers";
import type { PrusaPrinter } from "../prusa-fleet";
import { coreOneModel, printer } from "./fixtures";

export const checked = Date.parse("2026-12-08T19:40:00Z");
export const stamp = (offset = 0) => new Date(checked + offset * 1000).toISOString();

export const local = printer({
  id: "10000000-0000-4000-8000-000000000001",
  connection_revision: "10000000-0000-4000-8000-000000000002",
  name: "Workshop Core",
  location: "Bench",
  model: coreOneModel,
  job_state: "printing",
  job_started_at: checked / 1000 - 300,
  job_progress: null,
  remaining_seconds: null,
  details: noDetails,
});

const linkedRevision = "10000000-0000-4000-8000-000000000002";
export const cloud: PrusaPrinter = {
  id: "10000000-0000-4000-8000-000000000003",
  account_id: "10000000-0000-4000-8000-000000000004",
  revision: "10000000-0000-4000-8000-000000000005",
  local_id: local.id,
  local_revision: linkedRevision,
  name: "Private name",
  location: "Private location",
  model: "COREONE",
  connection: "Personal account",
  state: "PRINTING",
  online: true,
  checked_at: stamp(),
  observed_at: stamp(-1),
  cloud_snapshots: true,
  telemetry: {
    firmware: "6.4.1",
    nozzle_diameter_mm: 0.6,
    progress_percent: 54,
    time_remaining_seconds: 1800,
    estimated_end: stamp(1800),
    nozzle_temperature_c: 220,
    nozzle_target_temperature_c: 225,
    bed_temperature_c: 50,
    bed_target_temperature_c: 60,
  },
};

export const buddy = {
  id: "10000000-0000-4000-8000-000000000006",
  kind: "rtsp",
  shown: "rtsp://camera.fixture.test/live",
} satisfies NonNullable<PrusaPrinter["camera"]>;

export function toolhead(nozzle: Partial<NonNullable<Printer["toolheads"][number]["nozzle"]>> = {}) {
  return {
    label: "T1",
    temperature: 212,
    target: 0,
    active: true,
    nozzle: {
      diameter: null,
      material: null,
      flow: null,
      wear: null,
      max_temp: null,
      serial: null,
      filament: null,
      filament_id: null,
      filament_color: null,
      ...nozzle,
    },
  };
}
