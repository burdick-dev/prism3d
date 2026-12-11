// What the color page says about a color and how it is sold. Nothing here renders.

import type { Color, Filament, Source, StoreLink } from "../data/catalog";
import { NONE, sourceLine, sourceName } from "../data/format";

/** "#5EBDDB" → "94, 189, 219"; null for anything that is not a six-digit hex. */
export function rgbOf(hex: string | null): string | null {
  const match = hex ? /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex) : null;
  if (!match) return null;
  return match
    .slice(1)
    .map((pair) => Number.parseInt(pair, 16))
    .join(", ");
}

/** A number as the page shows it, with a true minus sign: -20.6 → "−20.6". */
const signed = (value: number) => String(value).replace("-", "−");

/** Catalog traits as words: ["industrially_compostable", "matte"] → "Industrially compostable, matte". */
export function traitsOf(traits: string[]): string {
  const words = traits.map((trait) => trait.replaceAll("_", " ")).join(", ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/** One of the color's values, and where it came from. */
export type Value = { label: string; value: string; source: string };

/** The color's codes, each with its catalog, in the design's order (Figma 177:3354). */
export function colorValues(color: Color): Value[] {
  const known = (label: string, value: string | null, field: string): Value =>
    value === null
      ? { label, value: NONE, source: "No catalog has it" }
      : { label, value, source: sourceLine(color.sources, field) };
  const rgb = rgbOf(color.hex);
  const td = known(
    "TD",
    color.transmission_distance !== null ? String(color.transmission_distance) : null,
    "transmission_distance",
  );
  const measured = color.measured?.transmission_distance;
  if (measured != null) {
    const note = `${measured} measured at ${sourceName("filamentcolors")}`;
    td.source = td.value === NONE ? note : `${td.source} · ${note}`;
  }
  return [
    rgb ? { label: "RGB", value: rgb, source: "From the catalog hex" } : known("RGB", null, "hex"),
    known("Lab", color.lab ? color.lab.map(signed).join(", ") : null, "lab"),
    td,
    known("RAL", color.ral, "ral"),
    known("Pantone", color.pantone, "pantone"),
    color.traits.length
      ? { label: "Traits", value: traitsOf(color.traits), source: sourceLine(color.sources, "traits") }
      : { label: "Traits", value: "None recorded", source: sourceName(color.origin) },
  ];
}

/** "PLA · 1.75 mm · #5EBDDB · TD 1.5 · You own 1". */
export function colorMeta(filament: Filament, color: Color, owned: number): string {
  return [
    filament.material,
    filament.diameters.length ? `${filament.diameters.join(" / ")} mm` : null,
    color.hex,
    color.transmission_distance !== null ? `TD ${color.transmission_distance}` : null,
    owned > 0 ? `You own ${owned}` : null,
  ]
    .filter(Boolean)
    .join(" · ");
}

const names = (sources: Source[]) => [...new Set(sources)].map(sourceName).join(" and ");

/**
 * Where the sizes' codes and spool came from: "SKU and GTIN from OpenPrintTag and Open Filament
 * DB. Spool 200 × 67 mm with a 53 mm hole, from Open Filament DB."
 */
export function productNote(color: Color): string {
  const sentences: string[] = [];
  const codes: string[] = [];
  const from: Source[] = [];
  for (const [field, label] of [
    ["sku", "SKU"],
    ["barcode", "GTIN"],
  ] as const) {
    const sources = color.sizes.flatMap((size) => (size[field] && size.sources[field] ? [size.sources[field]] : []));
    if (sources.length) {
      codes.push(label);
      from.push(...sources);
    }
  }
  if (codes.length) sentences.push(`${codes.join(" and ")} from ${names(from)}.`);
  const sized = color.sizes.find((size) => size.spool !== null);
  if (sized?.spool) {
    const { outer_diameter, width, hole_diameter } = sized.spool;
    const source = sized.sources.spool;
    const spool = `Spool ${outer_diameter} × ${width} mm with a ${hole_diameter} mm hole`;
    sentences.push(source ? `${spool}, from ${sourceName(source)}.` : `${spool}.`);
  }
  return sentences.join(" ");
}

/** One link per store across the color's sizes, the first link each store gives. */
export function colorStores(color: Color): StoreLink[] {
  const links = new Map<string, StoreLink>();
  for (const size of color.sizes) {
    for (const store of size.stores) if (!links.has(store.store)) links.set(store.store, store);
  }
  return [...links.values()];
}
