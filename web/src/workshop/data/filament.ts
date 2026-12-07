import type { Slot } from "./printers";

/** What the filament details say about a slot, row by row. A value the slot lacks is left out. */
export function filamentRows(slot: Slot): [string, string][] {
  const filament = slot.filament;
  const rows: [string, string | null][] = [
    ["Material", filament?.name ?? slot.material],
    ["Colour", slot.color],
    ["Nozzle", span(filament?.nozzle_min, filament?.nozzle_max, "°")],
    ["Bed", span(filament?.bed_min, filament?.bed_max, "°")],
    ["Density", filament?.density == null ? null : `${filament.density} g/cm³`],
    ["Pressure advance (K)", filament?.k == null ? null : filament.k.toFixed(3)],
  ];
  return rows.filter((row): row is [string, string] => row[1] != null);
}

function span(low: number | null | undefined, high: number | null | undefined, unit: string) {
  if (low == null || high == null) return null;
  return low === high ? `${low}${unit}` : `${low}–${high}${unit}`;
}

/** The heading: the colour's name when known, else the material. */
export function filamentTitle(slot: Slot) {
  return slot.filament?.color_name ?? slot.filament?.name ?? slot.material ?? "Filament";
}

/** Light text on a dark colour band, dark text on a light one. */
export function textOn(hex: string | null): "light" | "dark" {
  const match = hex?.match(/^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i);
  if (!match) return "dark";
  const [r, g, b] = match.slice(1).map((channel) => Number.parseInt(channel, 16) / 255);
  const luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  return luminance < 0.5 ? "light" : "dark";
}

/** Where the slot is, as the details' subtitle says it. */
export function slotPlace(slot: Slot, unitName: string | undefined) {
  if (slot.external) return `External ${slot.index}`;
  return unitName ? `Slot ${slot.index} · ${unitName}` : `Slot ${slot.index}`;
}
