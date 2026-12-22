import { materialName } from "../../material";
import type { Camera, CameraChoices, CameraConfig, Rotation } from "./camera";
import type { Details, NozzleInfo } from "./details";
import { needsPerson, type PrinterError } from "./errors";
import type { FleetPrinter } from "./fleet-printer";

export type Drawing = "toolchanger" | "single" | "enclosed" | "open-frame" | "open-toolchanger";

export type PrinterModel = {
  id: string;
  name: string;
  brand?: string | null;
  description: string;
  protocol: string;
  drawing: Drawing;
};

export type Toolhead = {
  label: string;
  temperature: number | null;
  target: number | null;
  active: boolean;
  /** The nozzle on this heater, when the printer describes it. */
  nozzle?: NozzleInfo;
};

export type Slot = {
  /** The slot's number within its unit, from 1. */
  index: number;
  loaded: boolean;
  material: string | null;
  color: string | null;
  /** The slot's unit, by its place in `details.units`. */
  unit?: number | undefined;
  /** A spool fed from outside any unit. */
  external?: boolean;
  /** The printer cannot say whether it holds filament (a Prusa printer): empty until a spool is assigned. */
  unreported?: boolean;
  /** How much filament is left, in percent, when the printer knows. */
  remaining?: number;
  filament?: Filament | undefined;
  /** The spool's RFID tag, when the printer read one, as the filament service stores it. */
  tag?: { kind: string; value: string } | undefined;
  /** For an external spool, its holder as the printer service keys it: "external:255". */
  holder?: string | undefined;
};

/** What the printer says about the filament in a slot. */
export type Filament = {
  name: string | null;
  color_name: string | null;
  id: string | null;
  nozzle_min: number | null;
  nozzle_max: number | null;
  k: number | null;
  brand?: string | null;
  bed_min?: number | null;
  bed_max?: number | null;
  density?: number | null;
  /** Whether the filament catalog filled in any of this. */
  cataloged?: boolean;
};

export type { Camera } from "./camera";

export type DeveloperMode = "on" | "off" | "unverified";
export type BambuControls = "verified" | "monitoring_only" | "manual";

export type Printer = {
  id: string;
  name: string;
  location?: string | null;
  address: string;
  status: string | null;
  job_state: string | null;
  job_name: string | null;
  job_progress: number | null;
  nozzle_temp: number | null;
  bed_temp: number | null;
  model: PrinterModel;
  toolheads: Toolhead[];
  chamber_temp: number | null;
  print_duration: number | null;
  /** The printer's own estimate of the seconds left, when it gives one. */
  remaining_seconds: number | null;
  slots: Slot[] | null;
  /** `null` when the printer has no light Prism3D can switch. */
  light_on: boolean | null;
  has_token: boolean;
  /** A Bambu printer's serial number. */
  serial?: string | null | undefined;
  /** The last mode reported by the Bambu connection, independent of a person's confirmation. */
  developer_mode?: DeveloperMode;
  bambu_controls?: BambuControls;
  /** Local connection version for Bambu consent and verified PrusaLink matches. */
  connection_revision?: string;
  /** Admin precondition for sharing the printer and camera shown in the builder. */
  overlay_revision?: string[];
  /** Advisory plate comparison during preparation, only sent to Admins. */
  preparation_result?: "checking" | "change" | "match" | "lighting" | "proportions" | "alignment" | "unavailable";
  details?: Details | undefined;
  /** The errors the printer reports, in Prism3D's words, most serious first. */
  errors?: PrinterError[];
  /** The heaters a person can set: toolhead labels, `bed`, and `chamber`. */
  settable?: string[];
  camera?: Camera | null | undefined;
  camera_rotation?: Rotation;
  camera_choices?: CameraChoices | undefined;
  camera_config?: CameraConfig;
  /** When Prism3D saw the last job end, in Unix seconds; null when it did not see it end. */
  job_ended_at?: number | null;
  /** Whether a person has said the plate is clear since the last job ended. */
  plate_cleared?: boolean;
  /** The key of the listed job's slicer plate image, which `/plate-image` serves, when it has one. */
  plate_image?: string | null;
  /** While the printer is not answering: when Prism3D last heard from it, in Unix seconds. */
  offline_since?: number | null;
  /** For a minute after the printer answers again: how long it was gone, in seconds. */
  offline_for?: number | null;
  /** For a minute after a job resumes: when it did, in Unix seconds. */
  resumed_at?: number | null;
  /** For a minute after a job resumes: how long it was paused, in seconds. */
  paused_for?: number | null;
  /** While a job is paused: when it paused, in Unix seconds, if Prism3D saw it pause. */
  paused_at?: number | null;
  /** While there is a job: when Prism3D first saw it, in Unix seconds. */
  job_started_at?: number | null;
  /** While the door is open during a job: when it opened, in Unix seconds. */
  door_opened_at?: number | null;
};

export type Reach = "offline" | "printing" | "paused" | "finished" | "stopped" | "failed" | "idle";

/** A job that ended, by how: it finished, a person stopped it, or the printer ended it with an error. */
const ended: Record<string, Reach> = { complete: "finished", cancelled: "stopped", error: "failed" };

/** A job that ended stays on the card until a person says its plate is clear; then it is Idle. */
export function reach(printer: Printer): Reach {
  if (printer.status === "unavailable") return "offline";
  const state = printer.job_state ?? "";
  if (state === "printing" || state === "paused") return state;
  const end = ended[state];
  if (end) return printer.plate_cleared ? "idle" : end;
  return "idle";
}

export type FleetStatus = "attention" | "printing" | "idle" | "offline";

/** A pause, an ended job on the plate, or a print with a Stop or Act error needs attention. */
export function fleetStatus(printer: FleetPrinter): FleetStatus | null {
  if ("snapshot" in printer) return printer.reading.filter;
  const state = reach(printer);
  if (state === "printing") return needsPerson(printer) ? "attention" : "printing";
  return state === "idle" || state === "offline" ? state : "attention";
}

export function fleetCounts(printers: readonly FleetPrinter[]) {
  const counts: Record<FleetStatus, number> = { attention: 0, printing: 0, idle: 0, offline: 0 };
  for (const printer of printers) {
    const status = fleetStatus(printer);
    if (status) counts[status] += 1;
  }
  return counts;
}

export function jobTitle(printer: Printer) {
  if (reach(printer) === "offline") return "Not reporting";
  const name = printer.job_name?.trim();
  return name ? name : "No active job";
}

export function progressPercent(printer: Printer) {
  if (printer.job_progress == null || reach(printer) === "offline") return null;
  if (reach(printer) === "idle") return null;
  return Math.round(printer.job_progress * 100);
}

const printingStates: Reach[] = ["printing", "paused"];

/** Seconds left: the printer's own estimate, or one from the time printed so far and the progress. */
export function secondsLeft(printer: Printer) {
  const progress = printer.job_progress;
  const elapsed = printer.print_duration;
  if (!printingStates.includes(reach(printer))) return null;
  if (printer.remaining_seconds != null) return Math.round(printer.remaining_seconds);
  if (progress == null || elapsed == null || progress < 0.01 || progress >= 1 || elapsed <= 0) return null;
  return Math.round((elapsed * (1 - progress)) / progress);
}

export function formatLeft(seconds: number) {
  const minutes = Math.max(1, Math.round(seconds / 60));
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (hours === 0) return `${minutes} m left`;
  return rest === 0 ? `${hours} h left` : `${hours} h ${rest} m left`;
}

export function slotLabel(slot: Slot) {
  if (!slot.loaded) return "Empty";
  return slot.material ? materialName(slot.material) : "Loaded";
}

export type Control = "pause" | "resume" | "stop" | "light_on" | "light_off";

export function bambuControls(printer: Printer): BambuControls | undefined {
  if (printer.model.protocol !== "bambu") return;
  if (printer.developer_mode === "off") return "monitoring_only";
  return printer.bambu_controls ?? "monitoring_only";
}

/** The card can show job actions from the last report, even when it can't send them. */
export function availableControls(printer: Printer) {
  const pause = printer.job_state === "printing";
  const resume = printer.job_state === "paused";
  return { pause, resume, stop: pause || resume, ...liveControls(printer), ...controlAccess(printer) };
}

/** Device controls need a live report; Move also needs a known, idle job state. */
function liveControls(printer: Printer) {
  if (reach(printer) === "offline") return { light: false, motion: undefined, online: false };
  return {
    light: printer.light_on !== null,
    motion: idle(printer) ? printer.details?.motion : undefined,
    online: true,
  };
}

/** Access gates command execution without hiding the controls the printer supports. */
function controlAccess(printer: Printer) {
  const access = bambuControls(printer);
  return {
    monitoring: access === "monitoring_only",
    automatic: access === undefined || access === "verified",
  };
}

/** Models an existing printer can switch to: those that speak its protocol. */
export function modelsLike(models: PrinterModel[] | null, printer: Printer) {
  return models?.filter((model) => model.protocol === printer.model.protocol) ?? null;
}

/**
 * Whether the printer is idle by its last job state, even offline. An unknown one is not: the service would refuse.
 */
export function idle(printer: Printer) {
  const state = printer.job_state;
  return state != null && state !== "printing" && state !== "paused";
}
