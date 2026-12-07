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
};

export type Slot = {
  index: number;
  loaded: boolean;
  material: string | null;
  color: string | null;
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
  slots: Slot[] | null;
  /** `null` when the printer has no light Prism3D can switch. */
  light_on: boolean | null;
  has_token: boolean;
};

export type Reach = "offline" | "printing" | "paused" | "finished" | "failed" | "idle";

export function reach(printer: Printer): Reach {
  if (printer.status === "unavailable") return "offline";
  switch (printer.job_state) {
    case "printing":
      return "printing";
    case "paused":
      return "paused";
    case "complete":
      return "finished";
    case "error":
    case "cancelled":
      return "failed";
    default:
      return "idle";
  }
}

export function fleetCounts(printers: Printer[]) {
  return printers.reduce(
    (counts, printer) => {
      const state = reach(printer);
      if (state === "offline") counts.offline += 1;
      else if (state === "printing") counts.printing += 1;
      else counts.idle += 1;
      return counts;
    },
    { printing: 0, idle: 0, offline: 0 },
  );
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

/** Seconds left, estimated from the time printed so far and the progress. */
export function secondsLeft(printer: Printer) {
  const progress = printer.job_progress;
  const elapsed = printer.print_duration;
  if (!printingStates.includes(reach(printer))) return null;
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

export type Reading = { label: string; value: number; active?: boolean };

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
      active: toolhead.active,
    }));
}

export function enclosureReadings(printer: Printer): Reading[] {
  const readings: Reading[] = [];
  if (printer.bed_temp != null) readings.push({ label: "Bed", value: printer.bed_temp });
  if (printer.chamber_temp != null) readings.push({ label: "Chamber", value: printer.chamber_temp });
  return readings;
}

export function slotLabel(slot: Slot) {
  if (!slot.loaded) return "Empty";
  return slot.material ?? "Loaded";
}

export type Control = "pause" | "resume" | "stop" | "light_on" | "light_off";

/** Which controls make sense now: Pause while printing, Resume while paused, Stop in either. */
export function availableControls(printer: Printer) {
  const state = reach(printer);
  return {
    pause: state === "printing",
    resume: state === "paused",
    stop: state === "printing" || state === "paused",
    light: state !== "offline" && printer.light_on !== null,
  };
}

/** The protocols whose connection fields the add and edit forms have. */
const formProtocols = ["moonraker", "prusalink"];

/** How a protocol's one secret is asked for. Moonraker needs a key only when its authorization is on. */
export function keyField(protocol: string) {
  return protocol === "prusalink"
    ? { label: "API key", required: true, hint: "The PrusaLink API key shown in the printer's network settings." }
    : { label: "API key (optional)", required: false, hint: "Only when Moonraker authorization is turned on." };
}

/** Models a person can pick when adding a printer from the screen. */
export function addableModels(models: PrinterModel[] | null) {
  return models?.filter((model) => formProtocols.includes(model.protocol)) ?? null;
}

/** Models an existing printer can switch to: those that speak its protocol. */
export function modelsLike(models: PrinterModel[] | null, printer: Printer) {
  return models?.filter((model) => model.protocol === printer.model.protocol) ?? null;
}
