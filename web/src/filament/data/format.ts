// How catalogue values read on the page. Missing values read as an em dash.

import type { Drying, Temperatures } from "./catalogue";

const NONE = "—";

/** `2285` → "2,285". */
export const thousands = (value: number) => value.toLocaleString("en");

/** "1 spool", "3 spools". */
export const counted = (value: number, one: string, many: string) => `${thousands(value)} ${value === 1 ? one : many}`;

/** The numbers of a range, without a unit: "190–230", or one end when only one is known. */
export function span(range: Temperatures): string {
  if (!range) return NONE;
  const ends = [range.min, range.max].filter((end): end is number => end !== null);
  if (ends.length === 0) return NONE;
  if (ends.length === 2 && ends[0] === ends[1]) return String(ends[0]);
  return ends.join("–");
}

/** A temperature range as a card shows it: "190–230°". */
export function degrees(range: Temperatures): string {
  const text = span(range);
  return text === NONE ? NONE : `${text}°`;
}

/** Drying as a card shows it: "55° · 6 h". */
export function drying(dry: Drying): string {
  const parts = [
    dry?.temperature != null ? `${dry.temperature}°` : null,
    dry?.hours != null ? `${dry.hours} h` : null,
  ].filter(Boolean);
  return parts.length ? parts.join(" · ") : NONE;
}

/** Grams as a size reads: 1000 → "1 kg", 2500 → "2.5 kg", 750 → "750 g". */
export function weight(grams: number): string {
  return grams >= 1000 ? `${thousands(grams / 1000)} kg` : `${thousands(grams)} g`;
}

/** "PLA · 1.75 mm · 28 colours". A filament sold in more than one diameter lists each. */
export function summary(material: string, diameters: number[], colours: number): string {
  const parts = [material];
  if (diameters.length) parts.push(`${diameters.join(" / ")} mm`);
  parts.push(counted(colours, "colour", "colours"));
  return parts.join(" · ");
}

/** The fill for a colour's swatch. A multicolour filament shows each of its colours. */
export function swatchFill(hex: string | null, hexes: string[] = []): string | undefined {
  const colours = hexes.length > 1 ? hexes : [];
  if (colours.length) return `conic-gradient(${colours.map(colour).join(", ")})`;
  return hex ? colour(hex) : undefined;
}

const colour = (hex: string) => (hex.startsWith("#") ? hex : `#${hex}`);
