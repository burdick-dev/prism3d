import type { Drying, Filament, Range } from "../data/catalog";
import { type FilamentType, isUnusual, type TypeProperty, type TypeValue } from "../data/filament-type";
import { counted, dryingOf, enclosureOf, NONE, rangeOf } from "../data/format";
import { materialName } from "../material";

export type FromType = { text: string; url: string | null; part?: string };
export type Typed = { value: string; fromType?: FromType[]; mixed?: boolean; unusual?: string };

export function fromTypeOf(value: TypeValue): FromType {
  const label = `Default for ${value.from_type.name}`;
  if (value.source === "catalog" && value.count !== null) {
    return { text: `${label} · ${counted(value.count, "filament", "filaments")}`, url: null };
  }
  return { text: label, url: value.source === "table" ? value.url : null };
}

const unusualOf = (value: TypeValue, show: (range: Range) => string) =>
  `Unusual for ${value.from_type.name}: usually ${show(value.usual)}`;

export const one = (range: Range) => range?.min ?? range?.max ?? null;

/** Keep the filament's value if known, and flag it if unusual. Otherwise use the type's default. */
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

function dryingHalf(typeValue: TypeValue | undefined, own: number | null, unit: string): Half {
  if (own !== null) {
    const unusual = typeValue && isUnusual(own, typeValue) ? unusualOf(typeValue, (r) => rangeOf(r, unit)) : undefined;
    return unusual ? { value: own, unusual } : { value: own };
  }
  const filled = typeValue ? one(typeValue.default) : null;
  return filled !== null && typeValue ? { value: filled, fromType: fromTypeOf(typeValue) } : { value: null };
}

/** Name each half when they have different sources, or the other half is the filament's own. */
function dryingSources(halves: readonly [string, Half][]): FromType[] {
  const filled = halves.flatMap(([part, half]) => (half.fromType ? [{ ...half.fromType, part }] : []));
  const own = halves.some(([, half]) => half.value !== null && !half.fromType);
  const sources = new Set(filled.map(({ text, url }) => `${text} ${url}`));
  const first = filled[0];
  return !own && sources.size === 1 && first ? [{ text: first.text, url: first.url }] : filled;
}

export function dryingNotNeeded(type: FilamentType | null, drying: Drying): Typed | null {
  const temperature = type?.values.drying_temp;
  const hours = type?.values.drying_hours;
  if (
    (drying?.temperature ?? drying?.hours ?? null) !== null ||
    temperature?.default !== null ||
    hours?.default !== null
  )
    return null;
  return { value: "Not needed", fromType: [fromTypeOf(temperature)] };
}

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

export function typedEnclosure(type: FilamentType | null, enclosure: Filament["enclosure"]): Typed {
  const typeValue = type?.values.enclosure;
  if (enclosure || !typeValue?.level) return { value: enclosureOf(enclosure) };
  return { value: enclosureOf(typeValue.level), fromType: [fromTypeOf(typeValue)] };
}

/** Name a more specific type, or the plastic behind a support material. */
export function typeNote(filament: { material: string; type: FilamentType | null; made_of?: string | null }): string {
  const name = materialName(filament.material);
  const type = filament.type;
  const typed = type && type.name !== filament.material && type.name !== name;
  const madeOf = filament.made_of && filament.made_of !== filament.material;
  return `${typed ? ` · type ${type.name}` : ""}${madeOf ? ` · made of ${filament.made_of}` : ""}`;
}

export const sourcesOf = (tile: Typed, own: string): FromType[] => [
  ...(!tile.fromType || tile.mixed ? [{ text: own, url: null }] : []),
  ...(tile.fromType ?? []),
];
