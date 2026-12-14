// A setting tile's value with its filament type's say (Figma 337:3078): a value no catalog gives
// the filament is filled in from its type and says so, and a maker's value outside the type's
// usual range is marked. Nothing here renders.

import type { Drying, Range } from "../data/catalog";
import { type FilamentType, isUnusual, type TypeProperty, type TypeValue } from "../data/filament-type";
import { counted, dryingOf, NONE, rangeOf } from "../data/format";

/** Where a value filled in from the type came from: "Default for PLA · 54 filaments", or
 * "Default for PLA" with the page of the catalog's table that states it. */
export type FromType = { text: string; url: string | null };

/** A tile's value, and what its type says about it. */
export type Typed = { value: string; fromType?: FromType; unusual?: string };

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
    return notNeeded ? { value: notNeeded, fromType: fromTypeOf(typeValue) } : { value: own };
  }
  return { value: show(typeValue.default), fromType: fromTypeOf(typeValue) };
}

/** Drying, its temperature and hours each from the filament or else from its type. */
export function typedDrying(type: FilamentType | null, drying: Drying): Typed {
  const parts = [
    { property: "drying_temp" as const, own: drying?.temperature ?? null, unit: "°C" },
    { property: "drying_hours" as const, own: drying?.hours ?? null, unit: "h" },
  ].map(({ property, own, unit }) => {
    const typeValue = type?.values[property];
    if (own !== null) {
      const usual = (range: Range) => rangeOf(range, unit);
      return { value: own, unusual: isUnusual(own, typeValue) && typeValue ? unusualOf(typeValue, usual) : undefined };
    }
    const filled = typeValue ? one(typeValue.default) : null;
    return { value: filled, fromType: filled !== null && typeValue ? fromTypeOf(typeValue) : undefined };
  });
  const [temperature, hours] = parts;
  const value = dryingOf({ temperature: temperature.value, hours: hours.value });
  const fromType = temperature.fromType ?? hours.fromType;
  const unusual = [temperature.unusual, hours.unusual].filter(Boolean).join(" · ") || undefined;
  return { value, ...(fromType ? { fromType } : {}), ...(unusual ? { unusual } : {}) };
}
