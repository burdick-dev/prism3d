import { materialName } from "../../material";
import type { Printer, Slot } from "./printers";

/** A quick choice in a setter: the loaded filament, Off, a material, or a fixed value. */
export type Chip = { label: string; value: number; color?: string | null };

/**
 * What a setter starts at and offers, the lowest value it takes other than 0 (off), how high it
 * goes, and the line under its presets.
 */
/**
 * What a setter offers. `start` is the value now; the setter opens at `opens` when given, such as
 * Off for a heater that can only be turned off, and otherwise at `start`.
 */
export type Choices = { start: number; opens?: number; chips: Chip[]; floor: number; limit: number; note: string };

/** The room's temperature when the printer reports no chamber, so has nothing better to go by. */
export const room = 25;

/**
 * The lowest target a heater takes other than off: a heater cannot cool below its surroundings.
 * Those are the chamber for the bed and nozzles when the printer reports one, and the room
 * otherwise.
 */
export function heaterFloor(printer: Printer, heater: string) {
  const around = heater !== "chamber" && printer.chamber_temp != null ? printer.chamber_temp : room;
  return Math.ceil(Math.max(around, 1));
}

/** Common materials' nozzle and bed temperatures, offered after the loaded filament. */
const materials: { name: string; nozzle: number; bed: number }[] = [
  { name: "PLA", nozzle: 220, bed: 55 },
  { name: "PETG", nozzle: 250, bed: 75 },
  { name: "ABS", nozzle: 260, bed: 90 },
];

const chamber = [35, 45, 60];

/** "#1f4fbf" from "#1F4FBFFF" or "#1f4fbf", to compare colors the printer and the AMS report. */
function color(value: string | null | undefined) {
  return value ? value.toLowerCase().slice(0, 7) : null;
}

/**
 * The loaded slot holding the filament a nozzle reports: the one slot with its filament id, or,
 * when several hold that filament, the one slot whose color the nozzle also reports. When that
 * still leaves more than one, it is not known which slot it is.
 */
export function slotFeeding(printer: Printer, label: string): Slot | undefined {
  const nozzle = printer.toolheads.find((each) => each.label === label)?.nozzle;
  const id = nozzle?.filament_id;
  if (!id) return undefined;
  const same = (printer.slots ?? []).filter((slot) => slot.loaded && slot.filament?.id === id);
  if (same.length <= 1) return same[0];
  const shade = color(nozzle.filament_color);
  const matched = shade ? same.filter((slot) => color(slot.color) === shade) : [];
  return matched.length === 1 ? matched[0] : undefined;
}

/** The highest target the service accepts for a heater, so nothing is offered that it refuses. */
export function heaterLimit(printer: Printer, heater: string) {
  if (heater === "bed") return 120;
  if (heater === "chamber") return 65;
  return printer.toolheads.find((toolhead) => toolhead.label === heater)?.nozzle?.max_temp ?? 300;
}

/** "PLA" from "PLA Silk+" or "PLA-CF", to tell a material preset from the loaded filament. */
function family(material: string | null | undefined) {
  return material?.split(/[\s-]/)[0]?.toUpperCase() ?? null;
}

/** The middle of a filament's range, to the nearest 5°. */
function middle(low: number, high: number) {
  return Math.round((low + high) / 10) * 5;
}

type Loaded = { slot: Slot; value: number };

/** The loaded filament the bed follows: the active toolhead's, else the first loaded one with a bed range. */
function loadedForBed(printer: Printer): Loaded | null {
  const active = printer.toolheads.find((toolhead) => toolhead.active) ?? printer.toolheads[0];
  const candidates = [active ? slotFeeding(printer, active.label) : undefined, ...(printer.slots ?? [])];
  const slot = candidates.find(
    (each) => each?.loaded && each.filament?.bed_min != null && each.filament?.bed_max != null,
  );
  const range = slot?.filament;
  if (!slot || range?.bed_min == null || range.bed_max == null) return null;
  return { slot, value: middle(range.bed_min, range.bed_max) };
}

/** The loaded filament feeding a nozzle and the temperature it wants there. */
function loadedForNozzle(printer: Printer, heater: string): Loaded | null {
  const slot = slotFeeding(printer, heater);
  const range = slot?.filament;
  if (!slot || range?.nozzle_min == null || range.nozzle_max == null) return null;
  return { slot, value: middle(range.nozzle_min, range.nozzle_max) };
}

/** The loaded filament and the temperature it wants on this heater, when the printer says. */
function loaded(printer: Printer, heater: string): Loaded | null {
  if (heater === "bed") return loadedForBed(printer);
  return loadedForNozzle(printer, heater);
}

function heaterName(heater: string) {
  if (heater === "bed") return "the bed";
  if (heater === "chamber") return "the chamber";
  return "this nozzle";
}

/** The chip for the loaded filament's temperature, held to the heater's limit when it wants more. */
function loadedChip(found: Loaded, limit: number): Chip {
  const value = Math.min(found.value, limit);
  const material = found.slot.material ? materialName(found.slot.material) : null;
  const name = material ?? found.slot.filament?.name ?? "Loaded";
  return { label: `${name} · ${value}°`, value, color: found.slot.color };
}

/** The fixed chips after Off: the chamber's temperatures, or the materials but the loaded one's. */
function presetChips(heater: string, found: Loaded | null): Chip[] {
  if (heater === "chamber") return chamber.map((value) => ({ label: `${value}°`, value }));
  const skip = family(found?.slot.material);
  return materials
    .filter((material) => material.name !== skip)
    .map((material) => {
      const value = heater === "bed" ? material.bed : material.nozzle;
      return { label: `${material.name} ${value}°`, value };
    });
}

/** The chips a heater can take: within its limit and its surroundings, the first of each value. */
function withinReach(chips: Chip[], floor: number, limit: number): Chip[] {
  return chips.filter(
    (chip, place) =>
      chip.value <= limit &&
      (chip.value === 0 || chip.value >= floor) &&
      chips.findIndex((each) => each.value === chip.value) === place,
  );
}

/**
 * A heater's setter (Figma, Temperature panel): it starts at the heater's target now, so Off when
 * it is off. The loaded filament's temperature is offered first with its color, then Off and the
 * other materials. Nothing is offered above the heater's limit or below its surroundings.
 */
export function heaterChoices(printer: Printer, heater: string, target: number | null | undefined): Choices {
  const limit = heaterLimit(printer, heater);
  const found = loaded(printer, heater);
  const floor = heaterFloor(printer, heater);
  const start = Math.min(limit, Math.max(0, Math.round(target ?? 0)));
  const chips = [
    ...(found ? [loadedChip(found, limit)] : []),
    { label: "Off", value: 0 },
    ...presetChips(heater, found),
  ];
  const note = `Up to ${limit} °C for ${heaterName(heater)}.`;
  return { start, chips: withinReach(chips, floor, limit), floor, limit, note };
}

/**
 * A heater's setter while the printer reports a fault on it: Off alone, since turning a faulty
 * heater off is the one safe change (ADR 0012).
 */
export function offOnly(choices: Choices, note: string): Choices {
  return { ...choices, opens: 0, chips: choices.chips.filter((chip) => chip.value === 0), limit: 0, note };
}

/** A fan's setter: Off and three speeds, starting at its speed now. */
export function fanChoices(percent: number): Choices {
  return {
    start: Math.round(percent),
    chips: [0, 50, 75, 100].map((value) => ({ label: value === 0 ? "Off" : `${value}%`, value })),
    floor: 1,
    limit: 100,
    note: "The slicer may change this again at the next layer.",
  };
}
