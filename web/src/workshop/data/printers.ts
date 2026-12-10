import type { Details, NozzleInfo } from "./details";
import { type PrinterError, panelError } from "./errors";

export type Drawing = "toolchanger" | "single" | "enclosed" | "open-frame" | "open-toolchanger";

export type PrinterModel = {
  id: string;
  name: string;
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
  unit?: number;
  /** A spool fed from outside any unit. */
  external?: boolean;
  /** How much filament is left, in percent, when the printer knows. */
  remaining?: number;
  filament?: Filament;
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
  /** Whether the filament catalogue filled in any of this. */
  catalogued?: boolean;
};

/** A printer's camera as the card sees it: never its password. */
export type Camera = {
  /** `unsupported` is an address Prism3D saves but cannot show yet: RTSPS or HLS. */
  kind: "rtsp" | "mjpeg" | "unsupported";
  /** The address without its user name, password, or query. */
  shown: string;
};

export type Printer = {
  id: string;
  name: string;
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
  serial?: string | null;
  details?: Details;
  /** The errors the printer reports, in Prism3D's words, most serious first. */
  errors?: PrinterError[];
  /** The heaters a person can set: toolhead labels, `bed`, and `chamber`. */
  settable?: string[];
  camera?: Camera | null;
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

/** Printing, idle, and offline; a pause, an ended job on the plate, or a Stop or Act error needs attention. */
export function fleetCounts(printers: Printer[]) {
  const counts = { printing: 0, attention: 0, idle: 0, offline: 0 };
  for (const printer of printers) {
    const state = reach(printer);
    if (state === "printing" && panelError(printer, state)) counts.attention += 1;
    else if (state === "printing" || state === "idle" || state === "offline") counts[state] += 1;
    else counts.attention += 1;
  }
  return counts;
}

export function visiblePrinters(printers: Printer[], query: string, hideOffline: boolean) {
  const needle = query.trim().toLowerCase();
  return printers.filter((printer) => {
    if (hideOffline && reach(printer) === "offline") return false;
    if (!needle) return true;
    return printer.name.toLowerCase().includes(needle);
  });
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

export type Reading = {
  label: string;
  value: number;
  /** The heater's name to the service: a toolhead's own label, `bed`, or `chamber`. */
  heater?: string;
  /** The heater's target, when the printer reports one; 0 or null is off. */
  target?: number | null;
  active?: boolean;
  /** The nozzle, for a toolhead's tile; its details open from the tile. */
  nozzle?: NozzleInfo;
  /** Whether the printer has more than one toolhead, so this one is In use or Idle. */
  several?: boolean;
  /** Whether the printer says which of several toolheads is active. */
  activeKnown?: boolean;
};

/** One tile per toolhead. A single toolhead is a nozzle, not "T1". */
export function toolheadReadings(printer: Printer): Reading[] {
  const toolheads = printer.toolheads ?? [];
  if (toolheads.length === 0) {
    return printer.nozzle_temp == null ? [] : [{ label: "Nozzle", value: printer.nozzle_temp }];
  }
  return toolheads
    .filter((toolhead) => toolhead.temperature != null)
    .map((toolhead) => ({
      label: toolheads.length === 1 ? "Nozzle" : toolhead.label,
      value: toolhead.temperature as number,
      heater: toolhead.label,
      target: toolhead.target,
      active: toolhead.active,
      nozzle: toolhead.nozzle,
      several: toolheads.length > 1,
      activeKnown: toolheads.some((each) => each.active),
    }));
}

export function enclosureReadings(printer: Printer): Reading[] {
  const readings: Reading[] = [];
  if (printer.bed_temp != null) readings.push({ label: "Bed", value: printer.bed_temp, heater: "bed" });
  if (printer.chamber_temp != null) readings.push({ label: "Chamber", value: printer.chamber_temp, heater: "chamber" });
  return readings;
}

export function slotLabel(slot: Slot) {
  if (!slot.loaded) return "Empty";
  return slot.material ?? "Loaded";
}

export type Control = "pause" | "resume" | "stop" | "light_on" | "light_off";

/** Pause while printing, Resume while paused, Stop in either; offline, those of its last job, disabled. */
export function availableControls(printer: Printer) {
  const online = reach(printer) !== "offline";
  const job = printer.job_state;
  return {
    pause: job === "printing",
    resume: job === "paused",
    stop: job === "printing" || job === "paused",
    light: online && printer.light_on !== null,
    online,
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
