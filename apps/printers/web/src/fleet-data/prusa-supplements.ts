import { cloudHeater, type PersonalPrinter } from "./fleet-printer";
import { type Printer, reach } from "./printers";
import type { Reading } from "./readings";

/** Private, presentation-only values. Never put them back on the workshop printer. */
export type Supplements = {
  fields: string[];
  hardware: string[];
  targets: Map<string, number>;
  missing: Reading[];
  progress?: number;
  remaining?: number;
  estimatedEnd?: string;
};

function currentState(local: Printer, cloud: PersonalPrinter, checked: number) {
  const stamp = cloud.snapshot.observed_at;
  const observed = typeof stamp === "string" ? Date.parse(stamp) / 1000 : NaN;
  // A batch can be saved after a new job starts. Save time alone is not evidence.
  if (!Number.isFinite(observed) || observed > checked) return false;
  const state = reach(local);
  if (!local.job_state || state !== cloud.reading.tone) return false;
  if (state !== "printing" && state !== "paused") return observed >= (local.job_ended_at ?? 0);
  return currentJob(local, observed);
}

function currentJob(local: Printer, observed: number) {
  const start = local.job_started_at;
  if (start == null || observed < start) return false;
  return observed >= Math.max(local.paused_at ?? 0, local.resumed_at ?? 0);
}

function supplementJob(result: Supplements, local: Printer, cloud: PersonalPrinter) {
  if (local.job_progress == null && cloud.progress !== null) {
    result.progress = cloud.progress;
    result.fields.push("Progress");
  }
  if (local.remaining_seconds != null) return;
  if (cloud.remaining !== null) {
    result.remaining = cloud.remaining;
    result.fields.push("Time left");
  }
  if (cloud.estimatedEnd) {
    result.estimatedEnd = cloud.estimatedEnd;
    result.fields.push("Est. finish");
  }
}

function supplementHeater(
  result: Supplements,
  cloud: PersonalPrinter,
  label: "Bed" | "Nozzle",
  value: number | null,
  target?: number | null,
) {
  const saved = cloudHeater(cloud.snapshot, label === "Bed" ? "bed" : "nozzle");
  if (value == null && saved.value == null) return;
  if (value == null && saved.value !== null) {
    result.missing.push({ label, value: saved.value, target: target ?? saved.target });
    result.fields.push(`${label} temperature`);
  }
  if (target == null && saved.target !== null) {
    result.targets.set(label, saved.target);
    result.fields.push(`${label} target`);
  }
}

export function supplements(
  local: Printer,
  cloud: PersonalPrinter,
  checked: number,
  live: boolean,
): Supplements | undefined {
  const result: Supplements = { fields: [], hardware: [], targets: new Map(), missing: [] };
  if (cloud.firmware) result.hardware.push(`Firmware ${cloud.firmware}`);
  supplementNozzle(result, local, cloud);
  if (live && currentState(local, cloud, checked)) {
    supplementJob(result, local, cloud);
    supplementHeater(result, cloud, "Bed", local.bed_temp, local.details?.bed_target);
    supplementNozzleHeat(result, local, cloud);
  }
  return result.fields.length + result.hardware.length ? result : undefined;
}

function supplementNozzle(result: Supplements, local: Printer, cloud: PersonalPrinter) {
  if (local.toolheads?.length > 1 || local.toolheads?.[0]?.nozzle?.diameter != null) return;
  if (cloud.diameter !== null) result.hardware.push(`Nozzle ${cloud.diameter} mm`);
}

function supplementNozzleHeat(result: Supplements, local: Printer, cloud: PersonalPrinter) {
  if (local.toolheads?.length > 1) return;
  const nozzle = local.toolheads?.[0];
  supplementHeater(result, cloud, "Nozzle", nozzle ? nozzle.temperature : local.nozzle_temp, nozzle?.target);
}
