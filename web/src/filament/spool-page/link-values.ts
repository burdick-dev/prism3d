// How Link to the catalog (Figma 299:3038) names and shows each value that differs, by the key
// edits use: "Bed", "50–60 °C". The names are the ones Edit filament and the filament and color
// pages use. Nothing here renders.

import type { Drying, Filament, Measurement, Range } from "../data/catalog";
import { amount, dryingOf, enclosureOf, hardnessOf, rangeOf, resultAmount, toleranceOf } from "../data/format";
import { propertyName } from "../filament-page/datasheet";
import { SECTIONS } from "./details-form";

type Shown = { label: string; text: (value: unknown) => string };

const plain = (value: unknown) => String(value);
const listed = (value: unknown) => (value as unknown[]).join(", ");
const unit = (name: string) => (value: unknown) => amount(value as number, name);
const range = (name: string) => (value: unknown) => rangeOf(value as Range, name);
const spool = (value: unknown) => {
  const { outer_diameter, width, hole_diameter } = value as Record<string, number>;
  return `${outer_diameter} × ${width} mm with a ${hole_diameter} mm hole`;
};

/** The values Edit filament does not list, with the names the filament and color pages give them. */
const more: Record<string, Shown> = {
  "filament.fan": { label: "Fan", text: range("%") },
  "filament.max_flow": { label: "Max flow", text: unit("mm³/s") },
  "filament.print_speed": { label: "Print speed", text: range("mm/s") },
  "filament.enclosure": { label: "Enclosure", text: (value) => enclosureOf(value as Filament["enclosure"]) },
  "filament.min_nozzle": { label: "Min nozzle", text: unit("mm") },
  "filament.shore_hardness": {
    label: "Shore hardness",
    text: (value) => hardnessOf(value as Filament["shore_hardness"]),
  },
  "filament.diameter_tolerance": { label: "Diameter tolerance", text: (value) => toleranceOf(value as number) },
  "color.hexes": { label: "Hexes", text: listed },
  "color.lab": { label: "Lab", text: listed },
  "color.ral": { label: "RAL", text: plain },
  "color.pantone": { label: "Pantone", text: plain },
  "color.traits": { label: "Traits", text: listed },
  "size.weight": { label: "Net when new", text: unit("g") },
  "size.empty_spool_weight": { label: "Empty spool", text: unit("g") },
  "size.barcode": { label: "GTIN", text: plain },
  "size.sku": { label: "SKU", text: plain },
  "size.spool": { label: "Spool", text: spool },
};

function fromSections(): Record<string, Shown> {
  const shown: Record<string, Shown> = {};
  for (const field of SECTIONS.flatMap((section) => section.fields)) {
    const text =
      field.kind === "range"
        ? range(field.unit ?? "")
        : field.kind === "drying"
          ? (value: unknown) => dryingOf(value as Drying)
          : field.kind === "number" && field.unit
            ? unit(field.unit)
            : plain;
    shown[field.key] = { label: field.label, text };
  }
  return shown;
}

const shown: Record<string, Shown> = { ...fromSections(), ...more };

const directions: Record<string, string> = { XY: ", X-Y", Z: ", Z" };

/** A data sheet result's name, "Tensile strength, X-Y", from its key `datasheet.tensile_strength.XY`. */
function resultLabel(key: string): string {
  const [, property = "", direction = "-"] = key.split(".");
  return propertyName(property) + (directions[direction] ?? "");
}

/** The name a value has, such as "Bed" or "Tensile strength, X-Y". */
export function labelOf(key: string): string {
  if (key.startsWith("datasheet.")) return resultLabel(key);
  return shown[key]?.label ?? key;
}

/** A value as the dialog shows it: "50–60 °C", "#555759", "160 g", "52 MPa". */
export function valueText(key: string, value: unknown): string {
  if (key.startsWith("datasheet.")) {
    const result = value as Partial<Pick<Measurement, "value" | "low" | "high" | "approximate">> & { unit: string };
    const { value: one = null, low = null, high = null, approximate = false } = result;
    return `${resultAmount({ value: one, low, high, approximate })} ${result.unit.replace(/m2$/, "m²")}`;
  }
  return (shown[key]?.text ?? plain)(value);
}
