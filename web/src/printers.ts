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
