import { materialName } from "../../material";
import type { Slot } from "./printers";

/** What the filament details say about a slot, row by row. A value the slot lacks is left out. */
export function filamentRows(slot: Slot): [string, string][] {
  const filament = slot.filament;
  const rows: [string, string | null][] = [
    ["Material", filament?.name ?? named(slot)],
    ["Color", slot.color],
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

/** The slot's material as screens name it: "PLA Support" for "PLA-S". */
const named = (slot: Slot) => (slot.material ? materialName(slot.material) : null);

/** The heading: the color's name when known, else the material. */
export function filamentTitle(slot: Slot) {
  if (!slot.loaded) return slot.unreported ? "No spool assigned" : "Empty";
  return slot.filament?.color_name ?? slot.filament?.name ?? named(slot) ?? "Filament";
}

/** Light text on a dark color band, dark text on a light one: whichever contrasts more. */
export function textOn(hex: string | null): "light" | "dark" {
  const band = luminance(hex);
  if (band == null) return "dark";
  const contrast = (a: number, b: number) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
  return contrast(band, 1) > contrast(band, ink) ? "light" : "dark";
}

/** The relative luminance of `--on-band-light` (#23262D), the dark text on a light band. */
const ink = 0.0193;

/** WCAG relative luminance, from sRGB channels linearised. */
function luminance(hex: string | null) {
  const match = hex?.match(/^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i);
  if (!match) return null;
  const [r = 0, g = 0, b = 0] = match.slice(1).map((channel) => {
    const value = Number.parseInt(channel, 16) / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** What a screen reader hears when the details open: "Cobalt Blue, PLA Basic, Bambu Lab, 94% left". */
export function filamentSummary(slot: Slot) {
  const title = filamentTitle(slot);
  if (!slot.loaded) return title;
  const product = slot.filament?.name ?? named(slot);
  const parts = [title, product === title ? null : product, slot.filament?.brand ?? null];
  if (slot.remaining != null) parts.push(`${Math.round(slot.remaining)}% left`);
  return parts.filter(Boolean).join(", ");
}

/** Where the slot is, as the details' subtitle says it. */
export function slotPlace(slot: Slot, unitName: string | undefined) {
  if (slot.external) return `External ${slot.index}`;
  return unitName ? `Slot ${slot.index} · ${unitName}` : `Slot ${slot.index}`;
}
