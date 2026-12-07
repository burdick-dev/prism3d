import type { Printer, Slot } from "./printers";

/** The quick choices in a temperature setter, and where they came from when not fixed. */
export type Presets = { values: number[]; source: string | null };

const fixed: Record<string, number[]> = { nozzle: [220, 260], bed: [55, 75, 90], chamber: [35, 45, 60] };

/** A range's bottom, middle (to the nearest 5), and top. */
function fromRange(low: number, high: number) {
  const middle = Math.round((low + high) / 10) * 5;
  return [...new Set([low, middle, high])];
}

/** The loaded slot holding the filament a nozzle reports, matched by the printer's filament id. */
function slotFeeding(printer: Printer, label: string): Slot | undefined {
  const toolhead = printer.toolheads.find((each) => each.label === label);
  const id = toolhead?.nozzle?.filament_id;
  if (!id) return undefined;
  return (printer.slots ?? []).find((slot) => slot.loaded && slot.filament?.id === id);
}

function source(slot: Slot, low: number, high: number) {
  return `${slot.filament?.name ?? slot.material ?? "Loaded filament"} · range ${low}–${high}°`;
}

/**
 * Presets for a heater: from the loaded filament's range when it is known, else a fixed set, and
 * never above the heater's limit. A nozzle uses its own filament; the bed uses the active
 * toolhead's, else any loaded filament's.
 */
export function presets(printer: Printer, heater: string): Presets {
  const found = unclamped(printer, heater);
  const ceiling = limit(printer, heater);
  return { ...found, values: found.values.filter((value) => value <= ceiling) };
}

/** The highest target the service accepts for a heater, so no preset is offered that it refuses. */
function limit(printer: Printer, heater: string) {
  if (heater === "bed") return 120;
  if (heater === "chamber") return 65;
  return printer.toolheads.find((toolhead) => toolhead.label === heater)?.nozzle?.max_temp ?? 300;
}

function unclamped(printer: Printer, heater: string): Presets {
  if (heater === "chamber") return { values: fixed.chamber, source: null };
  if (heater !== "bed") {
    const slot = slotFeeding(printer, heater);
    const low = slot?.filament?.nozzle_min;
    const high = slot?.filament?.nozzle_max;
    if (slot && low != null && high != null) return { values: fromRange(low, high), source: source(slot, low, high) };
    return { values: fixed.nozzle, source: null };
  }
  const active = printer.toolheads.find((toolhead) => toolhead.active) ?? printer.toolheads[0];
  const candidates = [active ? slotFeeding(printer, active.label) : undefined, ...(printer.slots ?? [])];
  const slot = candidates.find(
    (each) => each?.loaded && each.filament?.bed_min != null && each.filament?.bed_max != null,
  );
  const low = slot?.filament?.bed_min;
  const high = slot?.filament?.bed_max;
  if (slot && low != null && high != null) return { values: fromRange(low, high), source: source(slot, low, high) };
  return { values: fixed.bed, source: null };
}
