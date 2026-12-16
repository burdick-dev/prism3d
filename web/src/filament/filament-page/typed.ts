// A setting tile's value with its filament type's say (Figma 337:3078): a value no catalog gives
// the filament is filled in from its type and says so, and a maker's value outside the type's
// usual range is marked. Nothing here renders.

import { materialName } from "../../material";
import type { Drying, Filament, Range } from "../data/catalog";
import { type FilamentType, isUnusual, type TypeProperty, type TypeValue } from "../data/filament-type";
import { counted, dryingOf, enclosureOf, NONE, rangeOf } from "../data/format";

/** Where a value filled in from the type came from: "Default for PLA · 54 filaments", or
 * "Default for PLA" with the page of the catalog's table that states it. */
export type FromType = { text: string; url: string | null; part?: string };

/** A tile's value, and what its type says about it: where the parts filled in from the type came
 * from, and whether the rest is the filament's own (`mixed`), naming its catalog too. */
export type Typed = { value: string; fromType?: FromType[]; mixed?: boolean; unusual?: string };

/** How a value filled in from `value`'s type names where it came from. */
export function fromTypeOf(value: TypeValue): FromType {
  const label = `Default for ${value.from_type.name}`;
  if (value.source === "catalog" && value.count !== null) {
    return { text: `${label} · ${counted(value.count, "filament", "filaments")}`, url: null };
  }
  return { text: label, url: value.source === "table" ? value.url : null };
}

/** "Unusual for PLA: usually 190–230 °C". */
const unusualOf = (value: TypeValue, show: (range: Range) => string) =>
  `Unusual for ${value.from_type.name}: usually ${show(value.usual)}`;

/** One end of a type's default, for a setting that is one number. */
export const one = (range: Range) => range?.min ?? range?.max ?? null;

/**
 * A setting the filament gives as `raw`, written `own`, with its type's say. The filament's own
 * value is kept, and marked when it is unusual for the type; without one, the type's default fills
 * in, written by `show`. `notNeeded` is how a type that needs none of the setting reads, such as a
 * heated chamber for PLA.
 */
export function typed(
  type: FilamentType | null,
  property: TypeProperty,
  raw: number | Range,
  own: string,
  show: (range: Range) => string,
  notNeeded?: string,
): Typed {
  const typeValue = type?.values[property];
  if (!typeValue) return { value: own };
  if (own !== NONE) {
    return isUnusual(raw, typeValue) ? { value: own, unusual: unusualOf(typeValue, show) } : { value: own };
  }
  if (typeValue.default === null) {
    return notNeeded ? { value: notNeeded, fromType: [fromTypeOf(typeValue)] } : { value: own };
  }
  return { value: show(typeValue.default), fromType: [fromTypeOf(typeValue)] };
}

type Half = { value: number | null; fromType?: FromType; unusual?: string };

/** One half of drying: the filament's own, marked when unusual, or else its type's default. */
function dryingHalf(typeValue: TypeValue | undefined, own: number | null, unit: string): Half {
  if (own !== null) {
    const unusual = typeValue && isUnusual(own, typeValue) ? unusualOf(typeValue, (r) => rangeOf(r, unit)) : undefined;
    return unusual ? { value: own, unusual } : { value: own };
  }
  const filled = typeValue ? one(typeValue.default) : null;
  return filled !== null && typeValue ? { value: filled, fromType: fromTypeOf(typeValue) } : { value: null };
}

/** Where the halves filled in from the type came from. Each is named by its half when the other
 * half is the filament's own, or when the two came from different places. */
function dryingSources(halves: [string, Half][]): FromType[] {
  const filled = halves.filter(([, half]) => half.fromType);
  const own = halves.some(([, half]) => half.value !== null && !half.fromType);
  const texts = new Set(filled.map(([, half]) => `${half.fromType?.text} ${half.fromType?.url}`));
  if (!own && texts.size <= 1) return filled.slice(0, 1).map(([, half]) => half.fromType as FromType);
  return filled.map(([part, half]) => ({ ...(half.fromType as FromType), part }));
}

/** "Not needed", naming the type, for a filament that gives no drying of a type that says drying
 * is not needed, as PVDF's; else `null`. */
export function dryingNotNeeded(type: FilamentType | null, drying: Drying): Typed | null {
  const halves = [type?.values.drying_temp, type?.values.drying_hours];
  const own = drying?.temperature ?? drying?.hours ?? null;
  if (own !== null || !halves.every((half) => half?.default === null)) return null;
  return { value: "Not needed", fromType: [fromTypeOf(halves[0] as TypeValue)] };
}

/** Drying, its temperature and hours each from the filament or else from its type. A filament
 * that gives neither reads "Not needed" when its type says drying is not needed. */
export function typedDrying(type: FilamentType | null, drying: Drying): Typed {
  const notNeeded = dryingNotNeeded(type, drying);
  if (notNeeded) return notNeeded;
  const temperature = dryingHalf(type?.values.drying_temp, drying?.temperature ?? null, "°C");
  const hours = dryingHalf(type?.values.drying_hours, drying?.hours ?? null, "h");
  const halves: [string, Half][] = [
    ["Temperature", temperature],
    ["Hours", hours],
  ];
  const fromType = dryingSources(halves);
  const unusual = [temperature.unusual, hours.unusual].filter(Boolean).join(" · ");
  return {
    value: dryingOf({ temperature: temperature.value, hours: hours.value }),
    ...(fromType.length ? { fromType, mixed: halves.some(([, half]) => half.value !== null && !half.fromType) } : {}),
    ...(unusual ? { unusual } : {}),
  };
}

/** Whether the filament needs an enclosure: its own word, or else its type's. */
export function typedEnclosure(type: FilamentType | null, enclosure: Filament["enclosure"]): Typed {
  const typeValue = type?.values.enclosure;
  if (enclosure || !typeValue?.level) return { value: enclosureOf(enclosure) };
  return { value: enclosureOf(typeValue.level), fromType: [fromTypeOf(typeValue)] };
}

/** " · type PLA" after a filament's summary, when its type is not just its material, and
 * " · made of HIPS" when the maker's sheet says what it is made of and that is not its material,
 * as a support for ABS made of HIPS. */
export function typeNote(filament: { material: string; type: FilamentType | null; made_of?: string | null }): string {
  const name = materialName(filament.material);
  const type = filament.type && filament.type.name !== filament.material && filament.type.name !== name;
  const madeOf = filament.made_of && filament.made_of !== filament.material;
  return `${type ? ` · type ${filament.type?.name}` : ""}${madeOf ? ` · made of ${filament.made_of}` : ""}`;
}

/** The sources a tile names, in order: the filament's own catalog, written `own`, unless every
 * part of the value came from the type; then each place a part filled in from the type came from. */
export const sourcesOf = (tile: Typed, own: string): FromType[] => [
  ...(!tile.fromType || tile.mixed ? [{ text: own, url: null }] : []),
  ...(tile.fromType ?? []),
];
