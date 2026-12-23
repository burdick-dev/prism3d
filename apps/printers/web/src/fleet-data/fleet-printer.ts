import { type Camera, type FleetStatus, formatLeft, type Printer, type PrinterModel, type Reach } from "./printers";
import type { PrusaPrinter } from "./prusa-fleet";
import type { Reading } from "./readings";

// Only presentation is shared. A snapshot is not a local Printer and cannot
// be passed to the workshop's command, edit or power handlers.
export type FleetPrinter = Printer | PersonalPrinter;
export type PersonalPrinter = {
  id: string;
  name: string;
  location: string | null;
  model: PrinterModel;
  camera?: Camera | undefined;
  snapshot: PrusaPrinter;
  reading: { filter: FleetStatus | null; tone: Reach | "unknown"; label: string };
  progress: number | null;
  remaining: number | null;
  estimatedEnd: string | null;
  temperatures: Reading[];
  diameter: number | null;
  firmware: string | null;
};

function reading({ online, state }: PrusaPrinter): PersonalPrinter["reading"] {
  if (online === false) return { filter: "offline", tone: "offline", label: "Offline" };
  switch (state?.toUpperCase()) {
    case "PRINTING":
      return { filter: "printing", tone: "printing", label: "Printing" };
    case "IDLE":
      return { filter: "idle", tone: "idle", label: "Idle" };
    case "READY":
      return { filter: "idle", tone: "idle", label: "Ready" };
    case "PAUSED":
      return { filter: "attention", tone: "paused", label: "Paused" };
    case "ATTENTION":
      return { filter: "attention", tone: "paused", label: "Needs attention" };
    case "ERROR":
      return { filter: "attention", tone: "failed", label: "Error" };
    case "FAILED":
      return { filter: "attention", tone: "failed", label: "Failed" };
    case "STOPPED":
      return { filter: "attention", tone: "stopped", label: "Stopped" };
    case "FINISHED":
      return { filter: "attention", tone: "finished", label: "Finished" };
    case "OFFLINE":
      return { filter: "offline", tone: "offline", label: "Offline" };
    default:
      // Unknown is visible in All, never counted as idle or offline.
      return { filter: null, tone: "unknown", label: state || "Status unavailable" };
  }
}

function modelKey(name: string) {
  return name
    .toLowerCase()
    .replace(/^prusa\s*/, "")
    .replace(/[\s-]/g, "");
}

export function connectModel(name: string | null, models: PrinterModel[] | null): PrinterModel {
  // Match the catalog for grouping and artwork, not for identity or permissions.
  const key = modelKey(name ?? "");
  const model = models?.find((item) => item.protocol === "prusalink" && modelKey(item.name) === key);
  return {
    id: model?.id ?? `prusa-connect:${key}`,
    name: model?.name ?? name ?? "Prusa printer",
    brand: "Prusa",
    description: model?.description ?? "",
    drawing: model?.drawing ?? "single",
    protocol: "prusa-connect",
  };
}

function numberIn(value: number | null | undefined, min: number, max: number) {
  return value != null && Number.isFinite(value) && value >= min && value <= max ? value : null;
}

export function cloudHeater({ telemetry }: PrusaPrinter, heater: "nozzle" | "bed") {
  return {
    value: numberIn(telemetry?.[`${heater}_temperature_c`], -273.15, 1000),
    target: numberIn(telemetry?.[`${heater}_target_temperature_c`], 0, 1000),
  };
}

function temperatures(snapshot: PrusaPrinter): Reading[] {
  const readings: Reading[] = [];
  for (const heater of ["nozzle", "bed"] as const) {
    const { value, target } = cloudHeater(snapshot, heater);
    if (value !== null) readings.push({ label: heater === "nozzle" ? "Nozzle" : "Bed", value, target });
  }
  return readings;
}

function printEstimate(snapshot: PrusaPrinter, tone: PersonalPrinter["reading"]["tone"]) {
  const job = tone === "printing" || tone === "paused" ? snapshot.telemetry : null;
  const percent = numberIn(job?.progress_percent, 0, 100);
  const end = job?.estimated_end;
  return {
    progress: percent === null ? null : Math.floor(percent * 10) / 10,
    remaining: numberIn(job?.time_remaining_seconds, 0, Number.MAX_SAFE_INTEGER),
    estimatedEnd: typeof end === "string" && Number.isFinite(Date.parse(end)) ? end : null,
  };
}

export function snapshotTimeLeft(seconds: number) {
  return seconds < 60 ? "<1 m left" : formatLeft(seconds);
}

export function snapshotCheck({ checked_at }: PrusaPrinter) {
  return checked_at ? `Last checked ${new Date(checked_at).toLocaleString()}` : "Not synced yet";
}

export function personalPrinter(snapshot: PrusaPrinter, models: PrinterModel[] | null): PersonalPrinter {
  const status = snapshot.checked_at ? reading(snapshot) : reading({ ...snapshot, online: false });
  const firmware = snapshot.telemetry?.firmware;
  const camera = snapshot.camera;
  return {
    id: `prusa:${snapshot.account_id}:${snapshot.id}:${snapshot.revision}:${camera?.id ?? ""}`,
    camera: camera
      ? { kind: "rtsp", shown: camera.shown, buddy: { printerId: snapshot.id, cameraId: camera.id } }
      : undefined,
    name: snapshot.name,
    location: snapshot.location,
    model: connectModel(snapshot.model, models),
    snapshot,
    reading: status,
    ...printEstimate(snapshot, status.tone),
    temperatures: status.tone === "offline" ? [] : temperatures(snapshot),
    diameter: numberIn(snapshot.telemetry?.nozzle_diameter_mm, Number.EPSILON, 10),
    firmware: typeof firmware === "string" ? firmware.trim() : null,
  };
}
