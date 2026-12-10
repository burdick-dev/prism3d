import { slotPlace } from "./panel-text";
import type { Printer, Reach, Slot } from "./printers";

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
  /** The slot it is about, such as the one that ran out: its unit by place, and its number from 1. */
  slot?: { unit: number; index: number };
};

/** The message for filament that ran out, and for a door open during a job. */
export const RAN_OUT = "filament.ran_out";
export const DOOR_OPEN = "enclosure.door_open";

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

/** The slot a runout names, as the filament list has it. */
export function ranOutSlot(printer: Printer): Slot | null {
  const place = printer.errors?.find((error) => error.message === RAN_OUT)?.slot;
  if (!place) return null;
  return (
    printer.slots?.find((slot) => !slot.external && slot.unit === place.unit && slot.index === place.index) ?? null
  );
}

/**
 * What the panel says to do. A runout first names the slot and the filament it held, as in "AMS 1 ·
 * slot 2 · PETG Blue. Load the same filament, then resume."
 */
export function errorDetail(printer: Printer, error: PrinterError) {
  const slot = error.message === RAN_OUT ? ranOutSlot(printer) : null;
  if (!slot) return error.detail;
  const filament = [slot.material, slot.filament?.color_name].filter(Boolean).join(" ");
  return `${[slotPlace(printer, slot), filament].filter(Boolean).join(" · ")}. ${error.detail}`;
}

/** Whether the printer raises its open door as an error, which it does only during a job. */
export function doorRaised(printer: Printer) {
  return printer.errors?.some((error) => error.message === DOOR_OPEN) ?? false;
}
