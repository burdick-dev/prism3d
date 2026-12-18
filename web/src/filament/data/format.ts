// How catalog values read on the page. Missing values read as an em dash.

import { materialName } from "../../material";
import type { Drying, Filament, Measurement, Range, Source, Sources, Temperatures } from "./catalog";

export const NONE = "—";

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

/** What a data sheet result gives, without its unit: "52", "~1.24", "30–36", "≥ 30" or "≤ 35". */
export function resultAmount(result: Pick<Measurement, "value" | "low" | "high" | "approximate">): string {
  const { value, low, high } = result;
  const amount =
    value !== null
      ? String(value)
      : low !== null && high !== null
        ? `${low}–${high}`
        : low !== null
          ? `≥ ${low}`
          : high !== null
            ? `≤ ${high}`
            : NONE;
  return result.approximate && amount !== NONE ? `~${amount}` : amount;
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

/**
 * "PLA · 1.75 mm · 28 colors", or "PLA · 1.75 mm ± 0.02 · 28 colors" with the diameter's
 * tolerance. A filament sold in more than one diameter lists each.
 */
export function summary(
  material: string,
  diameters: number[],
  colors: number,
  tolerance: number | null = null,
): string {
  const parts = [materialName(material)];
  if (diameters.length) parts.push(`${diameters.join(" / ")} mm${tolerance !== null ? ` ± ${tolerance}` : ""}`);
  parts.push(counted(colors, "color", "colors"));
  return parts.join(" · ");
}

const sourceNames: Record<Source, string> = {
  maker: "Maker's data sheet",
  ofdb: "Open Filament DB",
  openprinttag: "OpenPrintTag",
};

/** A catalog's short name, as a value's source line shows it. A spool's copy taken from an older
 * catalog can name a source this one no longer has, such as the retired FilamentColors.xyz: that
 * shows as the id it was copied with. */
export const sourceName = (source: string) => sourceNames[source as Source] ?? source;

/** Where a value came from: the catalog's name, or that no catalog has it. */
export function sourceLine(sources: Sources, field: string): string {
  const source = sources[field];
  return source ? sourceName(source) : "No catalog has it";
}

/** A range with its unit: "190–230 °C", "80–100 %"; a missing range is an em dash. */
export function rangeOf(range: Range, unit: string): string {
  const text = span(range);
  return text === NONE ? NONE : `${text} ${unit}`;
}

/** A number with its unit, "21 mm³/s"; a missing number is an em dash. */
export const amount = (value: number | null, unit: string) => (value === null ? NONE : `${value} ${unit}`);

/** Drying as the print settings show it: "55 °C · 6 h", "55 °C", "8 h". */
export function dryingOf(dry: Drying): string {
  const parts = [
    dry?.temperature != null ? `${dry.temperature} °C` : null,
    dry?.hours != null ? `${dry.hours} h` : null,
  ].filter(Boolean);
  return parts.length ? parts.join(" · ") : NONE;
}

const enclosures: Record<NonNullable<Filament["enclosure"]>, string> = {
  required: "Required",
  recommended: "Recommended",
  not_needed: "Not needed",
};

/** Whether the filament needs an enclosed printer. */
export const enclosureOf = (enclosure: Filament["enclosure"]) => (enclosure ? enclosures[enclosure] : NONE);

/** "± 0.02 mm". */
export const toleranceOf = (tolerance: number | null) => (tolerance === null ? NONE : `± ${tolerance} mm`);

/** Shore hardness on its scale: "95A". */
export const hardnessOf = (hardness: Filament["shore_hardness"]) =>
  hardness ? `${hardness.value}${hardness.scale}` : NONE;

/** The fill for a color's swatch. A multicolor filament shows each of its colors. */
export function swatchFill(hex: string | null, hexes: string[] = []): string | undefined {
  const colors = hexes.length > 1 ? hexes : [];
  if (colors.length) return `conic-gradient(${colors.map(color).join(", ")})`;
  return hex ? color(hex) : undefined;
}

const color = (hex: string) => (hex.startsWith("#") ? hex : `#${hex}`);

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

/** "2026-12-01" → "Dec 1, 2026", as dates read in the United States. */
export function day(date: string): string {
  const [year, month, dayOfMonth] = date.slice(0, 10).split("-").map(Number);
  const months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
  return `${months[(month ?? 1) - 1]} ${dayOfMonth}, ${year}`;
}

/**
 * Meters of filament in `weight` grams of a filament `density` g/cm³ and `diameter` mm across:
 * 640 g of 1.32 g/cm³ at 1.75 mm is about 202 m. Null when the density is not known.
 */
export function meters(weight: number, density: number | null, diameter: number): number | null {
  if (!density || diameter <= 0) return null;
  const radius = diameter / 2;
  return weight / (density * Math.PI * radius * radius);
}
