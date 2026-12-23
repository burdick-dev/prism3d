import type { BrowserRuntime } from "@prism3d/shared/runtime";
import { controlPrinter, home, jog, removePrinter } from "../../fleet-data/commands";
import { availableControls, type Control, type Printer } from "../../fleet-data/printers";
import { type Axis, mayJog } from "./motion";
import { type PlugState, switchPlug } from "./power";

type PrinterAction =
  | { kind: "control"; control: Control }
  | { kind: "jog"; axis: Axis; distance: number }
  | { kind: "home" };
export type Action = PrinterAction | { kind: "power"; state: PlugState; revision: string } | { kind: "remove" };

export function bindingOf(printer: Printer) {
  return JSON.stringify([printer.id, printer.address, printer.model.protocol, printer.connection_revision]);
}

/** Check the latest report, not the snapshot represented by the clicked button. */
export function printerActionAvailable(printer: Printer, action: PrinterAction) {
  const { online, monitoring, motion, light, pause, resume, stop } = availableControls(printer);
  if (!online || monitoring) return false;
  if (action.kind === "control") {
    const { control } = action;
    if (control === "light_on" || control === "light_off")
      return light && (printer.light_on === true) === (control === "light_off");
    return { pause, resume, stop }[control];
  }
  return !!motion && (action.kind === "home" || mayJog(motion, action.axis, action.distance));
}

export function run(runtime: BrowserRuntime, printer: Printer, action: Action) {
  if (action.kind === "control") return controlPrinter(runtime, printer, action.control);
  if (action.kind === "jog") return jog(runtime, printer, action.axis, action.distance);
  if (action.kind === "home") return home(runtime, printer);
  if (action.kind === "remove") return removePrinter(runtime, printer);
  return switchPlug(runtime, { printerId: printer.id, state: action.state, revision: action.revision });
}
