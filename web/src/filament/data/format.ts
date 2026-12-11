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

/** 640 → "640 g", 1234.5 → "1,235 g". */
export const grams = (value: number) => `${thousands(Math.round(value))} g`;

/** How full a spool is, 0 to 1, for its meter. A spool weighed above its start reads full. */
export function fullness(remaining: number, starting: number): number {
  if (starting <= 0) return 0;
  return Math.min(1, Math.max(0, remaining / starting));
}

/** "24.99" in USD → "$24.99". An unknown currency code reads as "24.99 XYZ". */
export function money(amount: number, currency: string): string {
  try {
    return new Intl.NumberFormat("en", { style: "currency", currency }).format(amount);
  } catch {
    return `${amount.toFixed(2)} ${currency}`;
  }
}

/** "2026-12-01" → "1 Dec 2026". */
export function day(date: string): string {
  const [year, month, dayOfMonth] = date.slice(0, 10).split("-").map(Number);
  const months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
  return `${dayOfMonth} ${months[(month ?? 1) - 1]} ${year}`;
}

/**
 * Metres of filament in `weight` grams of a filament `density` g/cm³ and `diameter` mm across:
 * 640 g of 1.32 g/cm³ at 1.75 mm is about 202 m. Null when the density is not known.
 */
export function metres(weight: number, density: number | null, diameter: number): number | null {
  if (!density || diameter <= 0) return null;
  const radius = diameter / 2;
  return weight / (density * Math.PI * radius * radius);
}
