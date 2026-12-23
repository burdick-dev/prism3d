import type { Measurement } from "../data/catalog";
import { NONE, resultAmount } from "../data/format";
import type { DetailChanges, Values } from "../data/spool-details";
import { propertyName } from "../filament-page/datasheet";

type Kind = "text" | "needed" | "number" | "hex" | "range" | "drying" | "result";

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
    title: "Color",
    fields: [
      { key: "color.name", label: "Color name", kind: "needed" },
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

export function resultLabel(property: string, direction: string | null): string {
  return propertyName(property) + (direction === "XY" ? ", X-Y" : direction === "Z" ? ", Z" : "");
}

export function resultField(result: Measurement): Field {
  return {
    key: `datasheet.${result.property}.${result.direction ?? "-"}`,
    label: resultLabel(result.property, result.direction),
    kind: "result",
    unit: result.unit.replace(/m2$/, "m²"),
  };
}

export function record(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

const numeric = (value: unknown) => (typeof value === "number" ? value : null);
const withUnit = (value: number | null, unit?: string) =>
  value === null ? null : unit ? `${value} ${unit}` : String(value);

function resultAt(values: Values, key: string) {
  return values.filament.datasheet.find((each) => resultField(each).key === key);
}

function valueAt(values: Values, key: string): unknown {
  return key.split(".").reduce<unknown>((at, part) => (record(at) ? (at[part] ?? null) : null), values);
}

function rangeText(value: Record<string, unknown>, unit: string | undefined) {
  const min = numeric(value["min"]);
  const max = numeric(value["max"]);
  const ends = min !== null && max !== null && min !== max ? `${min}–${max}` : String(min ?? max ?? "");
  return ends ? `${ends} ${unit}` : "";
}

export function textOf(field: Field, values: Values): string {
  if (field.kind === "result") {
    const result = resultAt(values, field.key);
    return result ? `${resultAmount(result)} ${field.unit}` : "";
  }
  const value = valueAt(values, field.key);
  if (value === null) return "";
  if (field.kind === "range" && record(value)) return rangeText(value, field.unit);
  if (field.kind === "drying" && record(value)) {
    return [withUnit(numeric(value["temperature"]), "°C"), withUnit(numeric(value["hours"]), "h")]
      .filter(Boolean)
      .join(" · ");
  }
  if (field.kind === "number") return withUnit(numeric(value), field.unit) ?? "";
  return String(value);
}

const numbers = (text: string) => [...text.matchAll(/\d+(?:\.\d+)?/g)].map((match) => Number(match[0]));
type Parsed = { ok: true; value: unknown } | { ok: false; error: string };

export function parse(field: Field, text: string, current: Values): Parsed {
  const typed = text.trim();
  const refuse = (words: string): Parsed => ({ ok: false, error: `${field.label}: ${words}` });
  if (field.kind === "needed" || field.kind === "text") {
    return typed || field.kind === "text" ? { ok: true, value: typed } : refuse("it cannot be blank.");
  }
  if (!typed || typed === NONE) {
    return field.kind === "result" || field.key === "size.diameter"
      ? refuse("enter a number.")
      : { ok: true, value: null };
  }
  if (field.kind === "hex") {
    return /^#?[0-9a-f]{6}$/i.test(typed)
      ? { ok: true, value: `#${typed.replace("#", "").toUpperCase()}` }
      : refuse("type six digits, such as #4A4A4A.");
  }
  const value = field.kind === "result" ? resultOf(field, typed, current) : numbered(field, numbers(typed));
  return value === undefined ? refuse("that is not a value it can have.") : { ok: true, value };
}

function numbered(field: Field, found: number[]): unknown {
  const [first, second] = found;
  if (first === undefined || found.length > (field.kind === "number" ? 1 : 2)) return undefined;
  if (field.kind === "range") return { min: first, max: second ?? first };
  if (field.kind === "drying") return { temperature: first, hours: second ?? null };
  return first;
}

function resultOf(field: Field, typed: string, current: Values) {
  const ends = endsOf(typed);
  if (ends === undefined) return undefined;
  const result = resultAt(current, field.key);
  return {
    ...ends,
    approximate: typed.startsWith("~"),
    unit: result?.unit ?? field.unit ?? "",
    plus_minus: ends.value === null ? null : (result?.plus_minus ?? null),
    standard: result?.standard ?? null,
    made: result?.made ?? null,
  };
}

type Ends = { value: number | null; low: number | null; high: number | null };

function endsOf(typed: string): Ends | undefined {
  const found = numbers(typed);
  const [first, second] = found;
  if (first === undefined || found.length > 2) return undefined;
  if (second !== undefined) {
    return /\d\s*[–-]\s*\d/.test(typed) && first <= second ? { value: null, low: first, high: second } : undefined;
  }
  if (/^[≥>]/.test(typed)) return { value: null, low: first, high: null };
  if (/^[≤<]/.test(typed)) return { value: null, low: null, high: first };
  return { value: first, low: null, high: null };
}

export type Editing = { values: Values; copy: Values; typed: Record<string, string>; restored: Set<string> };

export function shownText(field: Field, editing: Editing): string {
  const typed = editing.typed[field.key];
  return typed ?? textOf(field, editing.restored.has(field.key) ? editing.copy : editing.values);
}

export function changesOf(
  fields: readonly Field[],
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
