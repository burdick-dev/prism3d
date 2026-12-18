import { describe, expect, test } from "bun:test";
import { copy12, values12 } from "../../__tests__/custom-fixtures";
import { changesOf, type Field, parse, resultField, SECTIONS, textOf } from "../details-form";

const fields = SECTIONS.flatMap((section) => section.fields);
const field = (key: string) => fields.find((each) => each.key === key) as Field;
const tensile = resultField(copy12.filament.datasheet[0] as (typeof copy12.filament.datasheet)[0]);

describe("Edit filament' fields", () => {
  test("show each value as the design writes it", () => {
    expect(textOf(field("filament.nozzle"), copy12)).toBe("190–230 °C");
    expect(textOf(field("filament.drying"), copy12)).toBe("55 °C · 6 h");
    expect(textOf(field("filament.density"), copy12)).toBe("1.32 g/cm³");
    expect(textOf(field("size.diameter"), copy12)).toBe("1.75 mm");
    expect(textOf(field("filament.chamber"), copy12)).toBe("");
    expect(textOf(field("color.hex"), copy12)).toBe("#5EBDDB");
    expect(tensile).toEqual({
      key: "datasheet.tensile_strength.XY",
      label: "Tensile strength, X-Y",
      kind: "result",
      unit: "MPa",
    });
    expect(textOf(tensile, copy12)).toBe("52 MPa");
    const range = { ...copy12.filament.datasheet[0], value: null, low: 48, high: 55, approximate: true };
    const ranged = { ...copy12, filament: { ...copy12.filament, datasheet: [range] } };
    expect(textOf(tensile, ranged as typeof copy12)).toBe("~48–55 MPa");
  });

  test("read what was typed, units and dashes aside", () => {
    expect(parse(field("filament.bed"), "50-60 °C", copy12)).toEqual({ ok: true, value: { min: 50, max: 60 } });
    expect(parse(field("filament.bed"), "55", copy12)).toEqual({ ok: true, value: { min: 55, max: 55 } });
    expect(parse(field("filament.drying"), "60 °C · 4 h", copy12)).toEqual({
      ok: true,
      value: { temperature: 60, hours: 4 },
    });
    expect(parse(field("color.hex"), "4a4a4a", copy12)).toEqual({ ok: true, value: "#4A4A4A" });
    expect(parse(field("filament.chamber"), "—", copy12)).toEqual({ ok: true, value: null });
    const kept = { approximate: false, unit: "MPa", plus_minus: null, standard: "ISO 527", made: null };
    expect(parse(tensile, "55 MPa", copy12)).toEqual({
      ok: true,
      value: { value: 55, low: null, high: null, ...kept },
    });
    expect(parse(tensile, "48–55 MPa", copy12)).toEqual({
      ok: true,
      value: { value: null, low: 48, high: 55, ...kept },
    });
    expect(parse(tensile, "≥ 48", copy12)).toEqual({ ok: true, value: { value: null, low: 48, high: null, ...kept } });
    expect(parse(tensile, "< 55", copy12)).toEqual({ ok: true, value: { value: null, low: null, high: 55, ...kept } });
    expect(parse(tensile, "~55", copy12)).toEqual({
      ok: true,
      value: { value: 55, low: null, high: null, ...kept, approximate: true },
    });
  });

  test("refuse what a value cannot be, in words", () => {
    expect(parse(field("brand"), "  ", copy12)).toEqual({ ok: false, error: "Brand: it cannot be blank." });
    expect(parse(field("color.hex"), "gray", copy12)).toEqual({
      ok: false,
      error: "Hex: type six digits, such as #4A4A4A.",
    });
    expect(parse(field("filament.bed"), "warm", copy12)).toEqual({
      ok: false,
      error: "Bed: that is not a value it can have.",
    });
    expect(parse(field("size.diameter"), "", copy12)).toEqual({ ok: false, error: "Diameter: enter a number." });
    expect(parse(tensile, "1 2", copy12).ok).toBe(false);
    expect(parse(tensile, "55–48 MPa", copy12)).toEqual({
      ok: false,
      error: `${tensile.label}: that is not a value it can have.`,
    });
  });

  test("send only what changed, and null for a value put back to the catalog's", () => {
    const editing = { values: values12.values, copy: values12.copy, typed: {}, restored: new Set<string>() };
    expect(changesOf(fields, editing)).toEqual({ ok: true, changes: {} });
    expect(changesOf(fields, { ...editing, typed: { "filament.nozzle": "200–220 °C" } })).toEqual({
      ok: true,
      changes: { "filament.nozzle": { min: 200, max: 220 } },
    });
    expect(changesOf(fields, { ...editing, restored: new Set(["filament.bed"]) })).toEqual({
      ok: true,
      changes: { "filament.bed": null },
    });
    expect(changesOf(fields, { ...editing, typed: { brand: "" } })).toEqual({
      ok: false,
      error: "Brand: it cannot be blank.",
    });
  });
});
