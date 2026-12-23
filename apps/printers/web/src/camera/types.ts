import type { FleetPrinter } from "../fleet-data/fleet-printer";
import { availableControls, type Control, type Printer } from "../fleet-data/printers";

export type CameraPresentation = "card" | "tile" | "floating" | "preview" | "row";
export type CameraAction = "play" | "float" | "dock" | "show-card" | "collapse" | "reopen";
export interface CameraActionDetail {
  readonly printerId: FleetPrinter["id"];
  readonly action: CameraAction;
}

/** The confirmed light state and user action, not permission to operate it automatically. */
export type FeedLight = { readonly on: boolean; readonly disabled?: boolean; readonly onToggle: () => void } | null;

export function feedLight(printer: Printer, onControl?: (control: Control) => void): FeedLight {
  const controls = availableControls(printer);
  if (!onControl || !controls.light) return null;
  const on = printer.light_on === true;
  return { on, disabled: controls.monitoring, onToggle: () => onControl(on ? "light_off" : "light_on") };
}
