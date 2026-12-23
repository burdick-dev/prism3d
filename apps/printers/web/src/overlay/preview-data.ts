import type { OverlayPrinter } from "../settings/overlay-api";
import type { OverlayData } from "./graphics";

const ended = new Map([
  ["complete", "Finished"],
  ["cancelled", "Stopped"],
  ["error", "Failed"],
]);

function reach(printer: OverlayPrinter) {
  if (printer.status === "unavailable") return "Offline";
  if (printer.job_state === "printing") return printer.details?.preparing ? "Preparing" : "Printing";
  if (printer.job_state === "paused") return "Paused";
  return printer.plate_cleared ? "Idle" : (ended.get(printer.job_state ?? "") ?? "Idle");
}

function secondsLeft({ remaining_seconds, job_progress, print_duration }: OverlayPrinter) {
  if (remaining_seconds != null) return Math.round(remaining_seconds);
  if (job_progress == null || print_duration == null || job_progress < 0.01 || job_progress >= 1 || print_duration <= 0)
    return;
  return Math.round((print_duration * (1 - job_progress)) / job_progress);
}

/** Model what the bearer endpoint shares using the builder's session-scoped printer view. */
export function previewData(printer: OverlayPrinter): OverlayData {
  const status = reach(printer);
  const identity = { name: printer.name, model: printer.model.name, status };
  if (status === "Offline") return identity;
  const head = printer.toolheads?.find((item) => item.active || printer.toolheads?.length === 1);
  const visible = {
    ...identity,
    nozzle: head?.temperature ?? printer.nozzle_temp ?? undefined,
    bed: printer.bed_temp ?? undefined,
    chamber: printer.chamber_temp ?? undefined,
  };
  if (status === "Idle") return visible;
  return {
    ...visible,
    file: printer.job_name?.split(/[/\\]/).pop()?.trim(),
    progress:
      status !== "Preparing" && printer.job_progress != null ? Math.round(100 * printer.job_progress) : undefined,
    layer: printer.details?.layer ?? undefined,
    total_layers: printer.details?.total_layers ?? undefined,
    left: status === "Printing" || status === "Paused" ? secondsLeft(printer) : undefined,
  };
}
