import type { Access } from "@prism3d/shared/runtime";
import type { Printer } from "./printers";

/** The current fleet only has observed jobs, not a verified queue owner. */
export function canOperate(access: Access, printer: Printer, localId = printer.id) {
  if (access.role === "admin") return true;
  return (
    access.role === "member" &&
    printer.status !== null &&
    printer.status !== "unavailable" &&
    ["standby", "complete", "cancelled", "error"].includes(printer.job_state ?? "") &&
    (access.printer_ids === null || access.printer_ids.includes(localId))
  );
}
