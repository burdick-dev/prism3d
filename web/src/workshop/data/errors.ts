import type { Printer, Reach } from "./printers";

/** What the print needs, from least to most (#89). */
export type Level = "info" | "check" | "act" | "stop";

/** An error the printer reports, in Prism3D's words, with its level settled by the service. */
export type PrinterError = {
  /** Prism3D's message id, such as `filament.ran_out`. */
  message: string;
  category: string;
  level: Level;
  title: string;
  detail: string;
  /** The printer's own code, as its maker writes it. */
  code?: string;
  /** The maker's page for the code, when there is one. */
  link?: string;
  /** The printer's own words, from a printer that gives text rather than a code. */
  said?: string;
};

export const levelLabel: Record<Level, string> = { info: "Info", check: "Check", act: "Act", stop: "Stop" };

/**
 * The error the card's panel shows (Figma, Event workflows): the most serious, when it is Stop or
 * Act and the job is running or still on the plate. An idle or offline printer shows none.
 */
export function panelError(printer: Printer, state: Reach): PrinterError | null {
  if (state === "idle" || state === "offline") return null;
  const first = printer.errors?.[0];
  return first && (first.level === "stop" || first.level === "act") ? first : null;
}
