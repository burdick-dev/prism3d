import type { Access } from "../../access";
import { idle, type Printer } from "./printers";

/** The current fleet only has observed jobs, not a verified queue owner. */
export function canOperate(access: Access, printer: Printer) {
  if (access.role === "admin") return true;
  return (
    access.role === "member" &&
    idle(printer) &&
    (access.printer_ids === null || access.printer_ids.includes(printer.id))
  );
}
