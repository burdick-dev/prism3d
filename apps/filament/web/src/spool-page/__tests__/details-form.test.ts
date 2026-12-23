import { expect, test } from "bun:test";
import type { Measurement } from "../../data/catalog";
import type { Values } from "../../data/spool-details";
import { changesOf, parse, resultField, SECTIONS, textOf } from "../details-form";
import { labelOf, valueText } from "../link-values";

const result: Measurement = {
  property: "tensile_strength",
  direction: "XY",
  value: 52,
  plus_minus: null,
  low: null,
  high: null,
  approximate: false,
  made: null,
  unit: "MPa",
  standard: "ISO 527",
  source: "ofdb",
};
const size = { weight: 1000, diameter: 1.75, refill: false, empty_spool_weight: 145 };
const copied: Values = {
  brand: "Example",
  filament: {
    name: "PLA",
    material: "PLA",
    diameters: [1.75],
    density: 1.32,
    nozzle: { min: 190, max: 230 },
    bed: { min: 50, max: 60 },
    chamber: null,
    drying: { temperature: 55, hours: 6 },
    datasheet: [result],
  },
  color: { name: "Aqua", hex: "#5EBDDB", hexes: [], transmission_distance: 2.9 },
  size,
  sizes: [size],
};
const fields = SECTIONS.flatMap((section) => section.fields);
const tensile = resultField(result);

function field(key: string) {
  const field = fields.find((each) => each.key === key);
  if (!field) throw new Error(`Unknown field: ${key}`);
  return field;
}

test("editable values show their units without conflating ranges and unknowns", () => {
  const keys = [
    "filament.nozzle",
    "filament.drying",
    "filament.density",
    "size.diameter",
    "filament.chamber",
    "color.hex",
  ];
  expect(keys.map((key) => textOf(field(key), copied))).toEqual([
    "190–230 °C",
    "55 °C · 6 h",
    "1.32 g/cm³",
    "1.75 mm",
    "",
    "#5EBDDB",
  ]);
  expect(tensile).toEqual({
    key: "datasheet.tensile_strength.XY",
    label: "Tensile strength, X-Y",
    kind: "result",
    unit: "MPa",
  });
  expect(textOf(tensile, copied)).toBe("52 MPa");
  const range = { ...result, value: null, low: 48, high: 55, approximate: true };
  expect(textOf(tensile, { ...copied, filament: { ...copied.filament, datasheet: [range] } })).toBe("~48–55 MPa");
});

test("typed units, a single endpoint, hex, and an explicitly unknown value are parsed", () => {
  expect(parse(field("filament.bed"), "50-60 °C", copied)).toEqual({ ok: true, value: { min: 50, max: 60 } });
  expect(parse(field("filament.bed"), "55", copied)).toEqual({ ok: true, value: { min: 55, max: 55 } });
  expect(parse(field("filament.drying"), "60 °C · 4 h", copied)).toEqual({
    ok: true,
    value: { temperature: 60, hours: 4 },
  });
  expect(parse(field("color.hex"), "4a4a4a", copied)).toEqual({ ok: true, value: "#4A4A4A" });
  expect(parse(field("filament.chamber"), "—", copied)).toEqual({ ok: true, value: null });
});

test("data sheet values keep their measurement metadata across a range, bound, and approximate result", () => {
  const kept = { approximate: false, unit: "MPa", plus_minus: null, standard: "ISO 527", made: null };
  expect(parse(tensile, "55 MPa", copied)).toEqual({ ok: true, value: { value: 55, low: null, high: null, ...kept } });
  expect(parse(tensile, "48–55 MPa", copied)).toEqual({ ok: true, value: { value: null, low: 48, high: 55, ...kept } });
  expect(parse(tensile, "≥ 48", copied)).toEqual({ ok: true, value: { value: null, low: 48, high: null, ...kept } });
  expect(parse(tensile, "< 55", copied)).toEqual({ ok: true, value: { value: null, low: null, high: 55, ...kept } });
  expect(parse(tensile, "~55", copied)).toEqual({
    ok: true,
    value: { value: 55, low: null, high: null, ...kept, approximate: true },
  });
});

test("required fields and invalid measurements are refused", () => {
  expect(parse(field("brand"), "  ", copied).ok).toBe(false);
  expect(parse(field("color.hex"), "gray", copied).ok).toBe(false);
  expect(parse(field("filament.bed"), "warm", copied).ok).toBe(false);
  expect(parse(field("size.diameter"), "", copied).ok).toBe(false);
  expect(parse(tensile, "1 2", copied).ok).toBe(false);
  expect(parse(tensile, "55–48 MPa", copied).ok).toBe(false);
});

test("filament edits send only changed values and null for a restored value", () => {
  const values = { ...copied, filament: { ...copied.filament, bed: { min: 25, max: 40 } } };
  const editing = { values, copy: copied, typed: {}, restored: new Set<string>() };
  expect(changesOf(fields, editing)).toEqual({ ok: true, changes: {} });
  expect(changesOf(fields, { ...editing, typed: { "filament.nozzle": "200–220 °C" } })).toEqual({
    ok: true,
    changes: { "filament.nozzle": { min: 200, max: 220 } },
  });
  expect(changesOf(fields, { ...editing, restored: new Set(["filament.bed"]) })).toEqual({
    ok: true,
    changes: { "filament.bed": null },
  });
  expect(changesOf(fields, { ...editing, typed: { brand: "" } }).ok).toBe(false);
});

test("link comparisons use the same value names and units as Edit filament", () => {
  expect([labelOf("filament.bed"), valueText("filament.bed", { min: 50, max: 60 })]).toEqual(["Bed", "50–60 °C"]);
  expect(valueText("filament.bed", { min: 60, max: 60 })).toBe("60 °C");
  expect([labelOf("color.hex"), valueText("color.hex", "#555759")]).toEqual(["Hex", "#555759"]);
  expect([labelOf("color.transmission_distance"), valueText("color.transmission_distance", 2.9)]).toEqual([
    "TD",
    "2.9",
  ]);
  expect([labelOf("size.empty_spool_weight"), valueText("size.empty_spool_weight", 160)]).toEqual([
    "Empty spool",
    "160 g",
  ]);
  expect(valueText("filament.drying", { temperature: 55, hours: 6 })).toBe("55 °C · 6 h");
  expect(valueText("filament.enclosure", "recommended")).toBe("Recommended");
  expect(valueText("color.traits", ["matte", "silk"])).toBe("matte, silk");
  expect(valueText("size.spool", { outer_diameter: 200, width: 67, hole_diameter: 53 })).toBe(
    "200 × 67 mm with a 53 mm hole",
  );
  expect(labelOf("datasheet.tensile_strength.XY")).toBe("Tensile strength, X-Y");
  expect(valueText("datasheet.impact_strength.-", { value: 4.2, unit: "kJ/m2" })).toBe("4.2 kJ/m²");
});
