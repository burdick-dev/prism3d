import { amount, dryingOf, NONE, rangeOf, resultAmount, toleranceOf } from "../data/format";
import { record, resultLabel, SECTIONS } from "./details-form";

type Shown = { label: string; text: (value: unknown) => string };
const plain = (value: unknown) => (value == null ? "" : String(value));
const listed = (value: unknown) => (Array.isArray(value) ? value.join(", ") : plain(value));
const number = (value: unknown) => (typeof value === "number" ? value : null);
const unit = (name: string) => (value: unknown) => amount(number(value), name);

const range = (name: string) => (value: unknown) => {
  return rangeOf(record(value) ? { min: number(value["min"]), max: number(value["max"]) } : null, name);
};

function spool(value: unknown) {
  if (!record(value)) return plain(value);
  return `${value["outer_diameter"]} × ${value["width"]} mm with a ${value["hole_diameter"]} mm hole`;
}

function drying(value: unknown) {
  return dryingOf(record(value) ? { temperature: number(value["temperature"]), hours: number(value["hours"]) } : null);
}

function enclosure(value: unknown) {
  if (value === "required") return "Required";
  if (value === "recommended") return "Recommended";
  if (value === "not_needed") return "Not needed";
  return NONE;
}

const more: Record<string, Shown> = {
  "filament.fan": { label: "Fan", text: range("%") },
  "filament.max_flow": { label: "Max flow", text: unit("mm³/s") },
  "filament.print_speed": { label: "Print speed", text: range("mm/s") },
  "filament.enclosure": { label: "Enclosure", text: enclosure },
  "filament.min_nozzle": { label: "Min nozzle", text: unit("mm") },
  "filament.shore_hardness": {
    label: "Shore hardness",
    text: (value) => (record(value) ? `${value["value"]}${value["scale"]}` : NONE),
  },
  "filament.diameter_tolerance": { label: "Diameter tolerance", text: (value) => toleranceOf(number(value)) },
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

function fromSections() {
  const shown: Record<string, Shown> = {};
  for (const field of SECTIONS.flatMap((section) => section.fields)) {
    let text = plain;
    if (field.kind === "range") text = range(field.unit ?? "");
    if (field.kind === "drying") text = drying;
    if (field.kind === "number" && field.unit) text = unit(field.unit);
    shown[field.key] = { label: field.label, text };
  }
  return shown;
}

const shown: Record<string, Shown> = { ...fromSections(), ...more };

export function labelOf(key: string): string {
  if (!key.startsWith("datasheet.")) return shown[key]?.label ?? key;
  const [, property = "", direction = "-"] = key.split(".");
  return resultLabel(property, direction);
}

export function valueText(key: string, value: unknown): string {
  if (!key.startsWith("datasheet.") || !record(value)) return (shown[key]?.text ?? plain)(value);
  const result = resultAmount({
    value: number(value["value"]),
    low: number(value["low"]),
    high: number(value["high"]),
    approximate: value["approximate"] === true,
  });
  const unit = typeof value["unit"] === "string" ? value["unit"].replace(/m2$/, "m²") : "";
  return `${result} ${unit}`.trim();
}
