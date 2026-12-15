import { materialName } from "../../material";
import { type NozzleInfo, nozzleSize } from "./details";
import { heaterLimit, slotFeeding } from "./presets";
import type { Printer, Slot } from "./printers";
import type { Reading } from "./readings";

/** Degrees within which a heater is at its target, and above which an Off heater is cooling. */
const near = 2;
const warm = 45;

/** "Left nozzle", "Nozzle", "T2", "Bed", "Chamber": the panel's title for a temperature tile. */
export function panelTitle(label: string) {
  return label === "Left" || label === "Right" ? `${label} nozzle` : label;
}

export type Tone = "heat" | "cool";

/** The target beside the reading, and the line under it: "At target", "Heating", "Off". */
export type PanelReading = { target: number | null; tone?: Tone; caption: string | null };

/**
 * What a heater's panel says about its target. A heater Prism3D can set whose target the printer
 * does not report says nothing, since the target is unknown rather than unset.
 */
export function panelReading({ value, target }: Reading, heated: boolean): PanelReading {
  if (target == null) return { target: null, caption: heated ? null : "No target set" };
  if (target <= 0) {
    return value > warm ? { target: null, tone: "cool", caption: "Cooling" } : { target: null, caption: "Off" };
  }
  const goal = Math.round(target);
  if (Math.abs(value - target) <= near) return { target: goal, caption: "At target" };
  return value < target
    ? { target: goal, tone: "heat", caption: "Heating" }
    : { target: goal, tone: "cool", caption: "Cooling" };
}

/** A row of a panel's details: a name, its value, and a second line under the value. */
export type Row = { name: string; value: string; detail?: string | null; color?: string | null };

/** "Hardened steel" with "High flow" or "Standard flow" under it. */
function flowText(flow: string | null) {
  if (!flow) return null;
  return /flow$/i.test(flow) ? flow : `${flow} flow`;
}

/** Where a slot is: "AMS 1 · slot 2", or "External spool". */
export function slotPlace(printer: Printer, slot: Slot) {
  if (slot.external) return "External spool";
  const unit = slot.unit == null ? null : (printer.details?.units[slot.unit]?.name ?? `AMS ${slot.unit + 1}`);
  return [unit, `slot ${slot.index}`].filter(Boolean).join(" · ");
}

/** The nozzle's loaded filament: "PLA · Bambu Green" with its color, and "PLA Basic · AMS 1 · slot 1". */
function loadedRow(printer: Printer, label: string, nozzle: NozzleInfo): Row | null {
  const slot = slotFeeding(printer, label);
  if (slot) {
    const material = slot.material ? materialName(slot.material) : null;
    const value = [material, slot.filament?.color_name].filter(Boolean).join(" · ") || "Loaded";
    const detail = [slot.filament?.name, slotPlace(printer, slot)].filter(Boolean).join(" · ");
    return { name: "Loaded", value, detail, color: slot.color };
  }
  // With no name, the color code is the only text that says which filament it is.
  const named = nozzle.filament ?? nozzle.filament_id ?? nozzle.filament_color;
  return named ? { name: "Loaded", value: named, color: nozzle.filament_color } : null;
}

/** A nozzle's rows: Diameter, Type with its flow, and the loaded filament; each left out when unknown. */
export function nozzleRows(printer: Printer, label: string, nozzle: NozzleInfo | undefined): Row[] {
  if (!nozzle) return [];
  const rows: (Row | null)[] = [
    nozzle.diameter == null ? null : { name: "Diameter", value: `${nozzleSize(nozzle.diameter)} mm` },
    nozzle.material ? { name: "Type", value: nozzle.material, detail: flowText(nozzle.flow) } : null,
    loadedRow(printer, label, nozzle),
  ];
  return rows.filter((row): row is Row => row != null);
}

/** The chamber's row when Prism3D can heat it: "Built in", "Up to 65 °C". */
export function chamberRows(printer: Printer, heated: boolean): Row[] {
  return heated ? [{ name: "Heater", value: "Built in", detail: `Up to ${heaterLimit(printer, "chamber")} °C` }] : [];
}

/** The setter's button: "Heat to 260°", "Cool to 40°", "Turn off", or "Set to 75%" for a fan. */
export function actionLabel(value: number, reading: number, unit: "°" | "%") {
  if (unit === "%") return `Set to ${value}%`;
  if (value === 0) return "Turn off";
  return value > reading ? `Heat to ${value}°` : `Cool to ${value}°`;
}
