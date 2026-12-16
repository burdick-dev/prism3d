// A catalog filament's type, as the filament service answers it with the filament: a base material
// plus the one printing trait that changes how it prints most, such as PLA-CF, with the type's
// default and usual range for each setting. Nothing here renders.

import type { Range } from "./catalog";

/** The settings and properties a type has values for. */
export type TypeProperty =
  | "nozzle"
  | "bed"
  | "chamber"
  | "print_speed"
  | "drying_temp"
  | "drying_hours"
  | "density"
  | "glass_transition"
  | "melting_temperature"
  | "enclosure";

/** Whether a filament needs an enclosed printer. */
export type EnclosureLevel = "required" | "recommended" | "not_needed";

/** A type's default and usual range for one setting or property. */
export type TypeValue = {
  /** A range's ends, or one value as both. `null` when the catalog's table says the setting is not
   * needed, such as a heated chamber for PLA, or that the plastic has none. */
  default: Range;
  /** A maker's value outside this is unusual for the type; `null` without a range. */
  usual: Range;
  /** The type the value was taken for, the type itself or its base: "default for PLA". */
  from_type: { id: string; name: string };
  /** `table`: the catalog's hand-written table, with the page that states it in `url`.
   * `catalog`: worked out from `count` of the type's filaments; `url` may name the table's page
   * whose range widened the usual range. */
  source: "table" | "catalog";
  url: string | null;
  count: number | null;
  /** The default of a property given as a level rather than a number: `enclosure`'s. `null` for
   * the rest. */
  level: EnclosureLevel | null;
};

export type FilamentType = {
  /** Such as "pla-cf". */
  id: string;
  /** Such as "PLA-CF". */
  name: string;
  /** The base material, such as "PLA". */
  base: string;
  /** Such as "CF"; `null` for the base's own type. */
  trait: string | null;
  /** By property; a property the catalog has no value for is missing. */
  values: Partial<Record<TypeProperty, TypeValue>>;
};

/** How a value filled in from the type is labelled: "default for PLA". */
export const defaultLabel = (value: TypeValue) => `default for ${value.from_type.name}`;

/** Whether a maker's `value`, one number or a range, has an end outside the type's usual range,
 * so it can be marked. Never without a usual range. */
export function isUnusual(value: number | Range, typeValue: TypeValue | undefined): boolean {
  const usual = typeValue?.usual;
  if (!usual || value === null) return false;
  const ends = typeof value === "number" ? [value] : [value.min, value.max];
  return ends.some(
    (end) => end !== null && ((usual.min !== null && end < usual.min) || (usual.max !== null && end > usual.max)),
  );
}
