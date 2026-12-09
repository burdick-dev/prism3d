import type { Printer, Slot } from "./printers";

/** A quick choice in a setter: the loaded filament, Off, a material, or a fixed value. */
export type Chip = { label: string; value: number; color?: string | null };

/** What a setter starts at and offers, how high it goes, and the line under its presets. */
export type Choices = { start: number; chips: Chip[]; limit: number; note: string };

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
 * A heater's setter (Figma, Temperature panel): it starts at the loaded filament's temperature,
 * offered first with its colour, then Off and the other materials. Without a known filament it
 * starts at the current target, and Off comes first. Nothing is offered above the heater's limit.
 */
export function heaterChoices(printer: Printer, heater: string, target: number | null | undefined): Choices {
  const limit = heaterLimit(printer, heater);
  const found = loaded(printer, heater);
  const chips: Chip[] = [];
  // The filament's temperature, or the heater's limit when the filament wants more.
  const start = found ? Math.min(found.value, limit) : Math.max(0, Math.round(target ?? 0));
  if (found) {
    const name = found.slot.material ?? found.slot.filament?.name ?? "Loaded";
    chips.push({ label: `${name} · ${start}°`, value: start, color: found.slot.color });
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
    (chip, place) => chip.value <= limit && chips.findIndex((each) => each.value === chip.value) === place,
  );
  const most = `Up to ${limit} °C for ${heaterName(heater)}.`;
  return {
    start,
    chips: offered,
    limit,
    note: found ? `Starts at the loaded filament's temperature. ${most}` : most,
  };
}

/** A fan's setter: Off and three speeds, starting at its speed now. */
export function fanChoices(percent: number): Choices {
  return {
    start: Math.round(percent),
    chips: [0, 50, 75, 100].map((value) => ({ label: value === 0 ? "Off" : `${value}%`, value })),
    limit: 100,
    note: "The slicer may change this again at the next layer.",
  };
}
