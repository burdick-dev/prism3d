// Edit details' fields (Figma 299:2945): each value as a field shows it, what a typed one becomes,
// and the changes Save sends. Nothing here renders.

import type { Measurement } from "../data/catalog";
import { NONE } from "../data/format";
import type { DetailChanges, Values } from "../data/spool-details";
import { propertyName } from "../filament-page/datasheet";

type Kind = "text" | "needed" | "number" | "hex" | "range" | "drying";

/** A field: the key its value has, its label, how it is typed, and its unit. */
export type Field = { key: string; label: string; kind: Kind; unit?: string };

export const SECTIONS: { title: string; fields: Field[] }[] = [
  {
    title: "Filament",
    fields: [
      { key: "brand", label: "Brand", kind: "needed" },
      { key: "filament.name", label: "Product", kind: "needed" },
      { key: "filament.material", label: "Material", kind: "needed" },
      { key: "size.diameter", label: "Diameter", kind: "number", unit: "mm" },
    ],
  },
  {
    title: "Colour",
    fields: [
      { key: "color.name", label: "Colour name", kind: "needed" },
      { key: "color.hex", label: "Hex", kind: "hex" },
      { key: "color.transmission_distance", label: "TD", kind: "number" },
      { key: "filament.density", label: "Density", kind: "number", unit: "g/cm³" },
    ],
  },
  {
    title: "Temperatures and drying",
    fields: [
      { key: "filament.nozzle", label: "Nozzle", kind: "range", unit: "°C" },
      { key: "filament.bed", label: "Bed", kind: "range", unit: "°C" },
      { key: "filament.chamber", label: "Chamber", kind: "range", unit: "°C" },
      { key: "filament.drying", label: "Drying", kind: "drying" },
    ],
  },
];

const directions: Record<string, string> = { XY: ", X-Y", Z: ", Z" };

/** A data sheet result as a field: "Tensile strength, X-Y", keyed `datasheet.tensile_strength.XY`. */
export function resultField(result: Measurement): Field {
  return {
    key: `datasheet.${result.property}.${result.direction ?? "-"}`,
    label: propertyName(result.property) + (directions[result.direction ?? ""] ?? ""),
    kind: "number",
    unit: result.unit.replace(/m2$/, "m²"),
  };
}

/** The value at `key` in `values`, such as `filament.bed`, or a data sheet result's value. */
function valueAt(values: Values, key: string): unknown {
  if (key.startsWith("datasheet.")) {
    const result = values.filament.datasheet.find((each) => resultField(each).key === key);
    return result?.value ?? null;
  }
  return key.split(".").reduce<unknown>((at, part) => (at as Record<string, unknown> | null)?.[part] ?? null, values);
}

const withUnit = (value: number | null | undefined, unit?: string) =>
  value == null ? null : unit ? `${value} ${unit}` : String(value);

/** A value as its field shows it: "190–230 °C", "55 °C · 6 h", "1.75 mm"; "" when unknown. */
export function textOf(field: Field, values: Values): string {
  const value = valueAt(values, field.key);
  if (value === null) return "";
  if (field.kind === "range") {
    const { min, max } = value as { min: number | null; max: number | null };
    const ends = min !== null && max !== null && min !== max ? `${min}–${max}` : String(min ?? max ?? "");
    return ends ? `${ends} ${field.unit}` : "";
  }
  if (field.kind === "drying") {
    const { temperature, hours } = value as { temperature: number | null; hours: number | null };
    return [withUnit(temperature, "°C"), withUnit(hours, "h")].filter(Boolean).join(" · ");
  }
  if (field.kind === "number") return withUnit(value as number, field.unit) ?? "";
  return String(value);
}

/** The numbers in what was typed, units and dashes aside: "190–230 °C" → [190, 230]. */
const numbers = (text: string) => [...text.matchAll(/\d+(?:\.\d+)?/g)].map((match) => Number(match[0]));

type Parsed = { ok: true; value: unknown } | { ok: false; error: string };

/** Values that must have a number, so cannot be left empty. */
const numberNeeded = (key: string) => key.startsWith("datasheet.") || key === "size.diameter";

/** What a typed value is sent as, or the words to show when it cannot be. */
export function parse(field: Field, text: string, current: Values): Parsed {
  const typed = text.trim();
  const refuse = (words: string): Parsed => ({ ok: false, error: `${field.label}: ${words}` });
  if (field.kind === "needed" || field.kind === "text") {
    return typed || field.kind === "text" ? { ok: true, value: typed } : refuse("it cannot be blank.");
  }
  if (!typed || typed === NONE) {
    return numberNeeded(field.key) ? refuse("enter a number.") : { ok: true, value: null };
  }
  if (field.kind === "hex") {
    return /^#?[0-9a-f]{6}$/i.test(typed)
      ? { ok: true, value: `#${typed.replace("#", "").toUpperCase()}` }
      : refuse("type six digits, such as #4A4A4A.");
  }
  const value = numbered(field, numbers(typed), current);
  return value === undefined ? refuse("that is not a value it can have.") : { ok: true, value };
}

/** A range, drying, number or data sheet result from the numbers typed; undefined for too few or many. */
function numbered(field: Field, found: number[], current: Values): unknown {
  const [first, second] = found;
  if (found.length < 1 || found.length > (field.kind === "number" ? 1 : 2)) return undefined;
  if (field.kind === "range") return { min: first, max: second ?? first };
  if (field.kind === "drying") return { temperature: first, hours: second ?? null };
  const result = current.filament.datasheet.find((each) => resultField(each).key === field.key);
  if (!result) return first;
  return { value: first, unit: result.unit, plus_minus: result.plus_minus, standard: result.standard };
}

/** The spool's values and the copied ones, with what is typed by key and the keys put back. */
export type Editing = { values: Values; copy: Values; typed: Record<string, string>; restored: Set<string> };

/** What a field shows: what was typed, else the copied value once put back, else the spool's. */
export function shownText(field: Field, editing: Editing): string {
  const typed = editing.typed[field.key];
  if (typed !== undefined) return typed;
  return textOf(field, editing.restored.has(field.key) ? editing.copy : editing.values);
}

/**
 * What Save sends: each field showing something other than the spool's value, and null for each
 * value put back to the catalog's.
 */
export function changesOf(
  fields: Field[],
  editing: Editing,
): { ok: true; changes: DetailChanges } | { ok: false; error: string } {
  const changes: DetailChanges = {};
  for (const field of fields) {
    const text = shownText(field, editing);
    if (editing.restored.has(field.key) && text === textOf(field, editing.copy)) {
      changes[field.key] = null;
      continue;
    }
    if (text === textOf(field, editing.values)) continue;
    const parsed = parse(field, text, editing.values);
    if (!parsed.ok) return parsed;
    changes[field.key] = parsed.value;
  }
  return { ok: true, changes };
}
