import type { NozzleInfo } from "./details";
import type { Printer } from "./printers";

/** A heater's reading as a tile shows it. */
export type Reading = {
  label: string;
  value: number;
  /** The heater's name to the service: a toolhead's own label, `bed`, or `chamber`. */
  heater?: string;
  /** The heater's target, when the printer reports one; 0 is off. */
  target?: number | null | undefined;
  active?: boolean;
  /** The nozzle, for a toolhead's tile; its details open from the tile. */
  nozzle?: NozzleInfo | undefined;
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
  if (printer.bed_temp != null) {
    readings.push({ label: "Bed", value: printer.bed_temp, heater: "bed", target: printer.details?.bed_target });
  }
  if (printer.chamber_temp != null) readings.push({ label: "Chamber", value: printer.chamber_temp, heater: "chamber" });
  return readings;
}
