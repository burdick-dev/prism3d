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

/** "#1f4fbf" from "#1F4FBFFF" or "#1f4fbf", to compare colours the printer and the AMS report. */
function colour(value: string | null | undefined) {
  return value ? value.toLowerCase().slice(0, 7) : null;
}

/**
 * The loaded slot holding the filament a nozzle reports: the one slot with its filament id, or,
 * when several hold that filament, the one slot whose colour the nozzle also reports. When that
 * still leaves more than one, it is not known which slot it is.
 */
export function slotFeeding(printer: Printer, label: string): Slot | undefined {
  const nozzle = printer.toolheads.find((each) => each.label === label)?.nozzle;
  const id = nozzle?.filament_id;
  if (!id) return undefined;
  const same = (printer.slots ?? []).filter((slot) => slot.loaded && slot.filament?.id === id);
  if (same.length <= 1) return same[0];
  const shade = colour(nozzle.filament_color);
  const matched = shade ? same.filter((slot) => colour(slot.color) === shade) : [];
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

/** The loaded filament and the temperature it wants on this heater, when the printer says. */
function loaded(printer: Printer, heater: string): { slot: Slot; value: number } | null {
  if (heater === "bed") {
    const active = printer.toolheads.find((toolhead) => toolhead.active) ?? printer.toolheads[0];
    const candidates = [active ? slotFeeding(printer, active.label) : undefined, ...(printer.slots ?? [])];
    const slot = candidates.find(
      (each) => each?.loaded && each.filament?.bed_min != null && each.filament?.bed_max != null,
    );
    const range = slot?.filament;
    return slot && range?.bed_min != null && range.bed_max != null
      ? { slot, value: middle(range.bed_min, range.bed_max) }
      : null;
  }
  const slot = slotFeeding(printer, heater);
  const range = slot?.filament;
  if (!slot || range?.nozzle_min == null || range.nozzle_max == null) return null;
  return { slot, value: middle(range.nozzle_min, range.nozzle_max) };
}

function heaterName(heater: string) {
  if (heater === "bed") return "the bed";
  if (heater === "chamber") return "the chamber";
  return "this nozzle";
}

/**
 * A heater's setter (Figma, Temperature panel): it starts at the heater's target now, so Off when
 * it is off. The loaded filament's temperature is offered first with its colour, then Off and the
 * other materials. Nothing is offered above the heater's limit or below its surroundings.
 */
export function heaterChoices(printer: Printer, heater: string, target: number | null | undefined): Choices {
  const limit = heaterLimit(printer, heater);
  const found = loaded(printer, heater);
  const chips: Chip[] = [];
  const floor = heaterFloor(printer, heater);
  const start = Math.min(limit, Math.max(0, Math.round(target ?? 0)));
  if (found) {
    // The filament's temperature, or the heater's limit when the filament wants more.
    const value = Math.min(found.value, limit);
    const name = found.slot.material ?? found.slot.filament?.name ?? "Loaded";
    chips.push({ label: `${name} · ${value}°`, value, color: found.slot.color });
  }
  chips.push({ label: "Off", value: 0 });
  if (heater === "chamber") {
    chips.push(...chamber.map((value) => ({ label: `${value}°`, value })));
  } else {
    const skip = family(found?.slot.material);
    for (const material of materials) {
      const value = heater === "bed" ? material.bed : material.nozzle;
      if (material.name !== skip) chips.push({ label: `${material.name} ${value}°`, value });
    }
  }
  const offered = chips.filter(
    (chip, place) =>
      chip.value <= limit &&
      (chip.value === 0 || chip.value >= floor) &&
      chips.findIndex((each) => each.value === chip.value) === place,
  );
  return { start, chips: offered, floor, limit, note: `Up to ${limit} °C for ${heaterName(heater)}.` };
}

/**
 * A heater's setter while the printer reports a fault on it: Off alone, since turning a faulty
 * heater off is the one safe change (ADR 0012 Amendment 4).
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
