import type { Color, Filament, Source, StoreLink } from "../data/catalog";
import { NONE, sourceLine, sourceName } from "../data/format";

export function rgbOf(hex: string | null): string | null {
  const match = hex ? /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex) : null;
  return match
    ? match
        .slice(1)
        .map((pair) => Number.parseInt(pair, 16))
        .join(", ")
    : null;
}

const signed = (value: number) => String(value).replace("-", "−");

export function traitsOf(traits: readonly string[]): string {
  const words = traits.map((trait) => trait.replaceAll("_", " ")).join(", ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}

type Value = { label: string; value: string; source: string };

export function colorValues(color: Color): Value[] {
  const known = (label: string, value: string | null, field: string): Value =>
    value === null
      ? { label, value: NONE, source: "No catalog has it" }
      : { label, value, source: sourceLine(color.sources, field) };
  const rgb = rgbOf(color.hex);
  const hexNotPublished = color.hex === null && color.hexes.length === 0;
  return [
    rgb
      ? { label: "RGB", value: rgb, source: "From the catalog hex" }
      : { label: "RGB", value: NONE, source: hexNotPublished ? "No published color code" : "No catalog has it" },
    known("Lab", color.lab ? color.lab.map(signed).join(", ") : null, "lab"),
    known(
      "Transmission distance (TD)",
      color.transmission_distance !== null ? String(color.transmission_distance) : null,
      "transmission_distance",
    ),
    known("RAL", color.ral, "ral"),
    known("Pantone", color.pantone, "pantone"),
    color.traits.length
      ? { label: "Traits", value: traitsOf(color.traits), source: sourceLine(color.sources, "traits") }
      : { label: "Traits", value: "None recorded", source: sourceName(color.origin) },
  ];
}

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

const names = (sources: readonly Source[]) => [...new Set(sources)].map(sourceName).join(" and ");

/** Name where the sizes' codes and spool dimensions came from. */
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
    const source = sized.sources["spool"];
    const spool = `Spool ${outer_diameter} × ${width} mm with a ${hole_diameter} mm hole`;
    sentences.push(source ? `${spool}, from ${sourceName(source)}.` : `${spool}.`);
  }
  return sentences.join(" ");
}

export function colorStores(color: Color): StoreLink[] {
  const links = new Map<string, StoreLink>();
  for (const size of color.sizes) {
    for (const store of size.stores) if (!links.has(store.store)) links.set(store.store, store);
  }
  return [...links.values()];
}
