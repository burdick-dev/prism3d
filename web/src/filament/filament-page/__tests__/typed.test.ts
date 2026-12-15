import { describe, expect, test } from "bun:test";
import type { Range } from "../../data/catalog";
import type { FilamentType, TypeValue } from "../../data/filament-type";
import { rangeOf } from "../../data/format";
import { fromTypeOf, sourcesOf, typed, typedDrying, typeNote } from "../typed";

const value = (fields: Partial<TypeValue>): TypeValue => ({
  default: { min: 190, max: 220 },
  usual: { min: 190, max: 230 },
  from_type: { id: "pla", name: "PLA" },
  source: "table",
  url: "https://example.com/pla",
  count: null,
  ...fields,
});
const type = (values: FilamentType["values"]): FilamentType => ({
  id: "pla-cf",
  name: "PLA-CF",
  base: "PLA",
  trait: "CF",
  values,
});
const degrees = (range: Range) => rangeOf(range, "°C");
const nozzle = (raw: Range, values: FilamentType["values"], notNeeded?: string) =>
  typed(type(values), "nozzle", raw, degrees(raw), degrees, notNeeded);

describe("a setting with its type's say", () => {
  test("the filament's own value is kept, and marked only outside the usual range", () => {
    expect(nozzle({ min: 200, max: 220 }, { nozzle: value({}) })).toEqual({ value: "200–220 °C" });
    expect(nozzle({ min: 200, max: 260 }, { nozzle: value({}) })).toEqual({
      value: "200–260 °C",
      unusual: "Unusual for PLA: usually 190–230 °C",
    });
  });

  test("a missing value takes the type's default, naming the type it was taken for", () => {
    expect(nozzle(null, { nozzle: value({ from_type: { id: "pla", name: "PLA" } }) })).toEqual({
      value: "190–220 °C",
      fromType: [{ text: "Default for PLA", url: "https://example.com/pla" }],
    });
  });

  test("a type that needs none reads as not needed only where the setting says how", () => {
    expect(nozzle(null, { nozzle: value({ default: null, usual: null }) }, "Not needed").value).toBe("Not needed");
    expect(nozzle(null, { nozzle: value({ default: null, usual: null }) })).toEqual({ value: "—" });
  });

  test("without a type, or a value for the property, nothing is added", () => {
    expect(typed(null, "nozzle", null, "—", degrees)).toEqual({ value: "—" });
    expect(nozzle(null, { bed: value({}) })).toEqual({ value: "—" });
  });

  test("a default worked out from the catalog counts its filaments, and names no page", () => {
    expect(fromTypeOf(value({ source: "catalog", count: 54, url: "https://example.com/widened" }))).toEqual({
      text: "Default for PLA · 54 filaments",
      url: null,
    });
  });
});

describe("drying with its type's say", () => {
  const values = {
    drying_temp: value({ default: { min: 50, max: 50 }, usual: { min: 40, max: 60 } }),
    drying_hours: value({ default: { min: 8, max: 8 }, usual: { min: 4, max: 12 }, source: "catalog", count: 3 }),
  };

  test("a half filled in from the type is named beside the filament's own", () => {
    expect(typedDrying(type(values), { temperature: 55, hours: null })).toEqual({
      value: "55 °C · 8 h",
      fromType: [{ text: "Default for PLA · 3 filaments", url: null, part: "Hours" }],
      mixed: true,
    });
  });

  test("both halves from the type name each source, or one when they share it", () => {
    expect(typedDrying(type(values), null)).toEqual({
      value: "50 °C · 8 h",
      fromType: [
        { text: "Default for PLA", url: "https://example.com/pla", part: "Temperature" },
        { text: "Default for PLA · 3 filaments", url: null, part: "Hours" },
      ],
      mixed: false,
    });
    const shared = { ...values, drying_hours: value({ default: { min: 8, max: 8 } }) };
    expect(typedDrying(type(shared), null)).toEqual({
      value: "50 °C · 8 h",
      fromType: [{ text: "Default for PLA", url: "https://example.com/pla" }],
      mixed: false,
    });
  });

  test("an unusual temperature is marked, beside an hours default", () => {
    expect(typedDrying(type(values), { temperature: 80, hours: 6 })).toEqual({
      value: "80 °C · 6 h",
      unusual: "Unusual for PLA: usually 40–60 °C",
    });
    expect(typedDrying(type(values), { temperature: 80, hours: null }).unusual).toBe(
      "Unusual for PLA: usually 40–60 °C",
    );
  });
});

describe("the type in the header", () => {
  test("is named only when it is not just the material", () => {
    expect(typeNote({ material: "PLA", type: type({}) })).toBe(" · type PLA-CF");
    expect(typeNote({ material: "PLA-CF", type: type({}) })).toBe("");
    expect(typeNote({ material: "PLA", type: null })).toBe("");
  });

  test("a support's type is its material's name, and what it is made of follows", () => {
    const support = { ...type({}), id: "abs-support", name: "ABS Support", base: "ABS", trait: "Support" };
    expect(typeNote({ material: "ABS-S", type: support, made_of: "HIPS" })).toBe(" · made of HIPS");
    expect(typeNote({ material: "ABS-S", type: support, made_of: null })).toBe("");
    expect(typeNote({ material: "PLA", type: null, made_of: "PLA" })).toBe("");
  });
});

describe("the sources a tile names", () => {
  const fromType = { text: "Default for PLA", url: null, part: "Hours" };

  test("the filament's own catalog, unless the whole value came from the type", () => {
    expect(sourcesOf({ value: "200 °C" }, "Open Filament DB")).toEqual([{ text: "Open Filament DB", url: null }]);
    expect(sourcesOf({ value: "50 °C", fromType: [fromType] }, "No catalog has it")).toEqual([fromType]);
    expect(sourcesOf({ value: "55 °C · 8 h", fromType: [fromType], mixed: true }, "Open Filament DB")).toEqual([
      { text: "Open Filament DB", url: null },
      fromType,
    ]);
  });
});
