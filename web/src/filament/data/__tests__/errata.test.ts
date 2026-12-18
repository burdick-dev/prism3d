import { describe, expect, test } from "bun:test";
import { groups, propertyName } from "../../filament-page/datasheet";
import type { Erratum } from "../catalog";
import { heldBack, notesByTile, sheetNotes, stated, why } from "../errata";

const erratum = (fields: Partial<Erratum>): Erratum => ({
  source: "maker",
  url: "https://example.com/tds.pdf",
  property: "tensile_modulus",
  direction: "Z",
  value: 1230,
  plus_minus: 1430,
  unit: "MPa",
  quote: "Tensile modulus (Z) ISO 527 1230 ± 1430 MPa",
  reason: "its reader doubts the pieces were printed",
  kind: "doubted",
  ...fields,
});

const bed = erratum({
  property: "bed",
  direction: null,
  value: 160,
  plus_minus: null,
  unit: "°C",
  quote: null,
  kind: "failed_check",
  reason: "160 is outside 0 to 150",
});
const modulus = erratum({});
const unplaced = erratum({
  property: null,
  direction: null,
  value: null,
  plus_minus: null,
  unit: null,
  quote: "Elongation at break > 650 %",
  kind: "excluded_by_rule",
  reason: "a bound, not one exact result",
});

describe("values held back from a sheet", () => {
  test("those placed on a property are numbered in order; the rest are unplaced", () => {
    const held = heldBack([bed, unplaced, modulus]);
    expect(held.notes.map((note) => [note.number, note.erratum.property])).toEqual([
      [1, "bed"],
      [2, "tensile_modulus"],
    ]);
    expect(held.unplaced).toEqual([unplaced]);
  });

  test("a print setting's note goes to its tile, and the rest to the data sheet", () => {
    const held = heldBack([bed, modulus, erratum({ property: "drying_hours", direction: null })]);
    const tiles = notesByTile(held);
    expect(tiles.get("bed")?.map((note) => note.number)).toEqual([1]);
    expect(tiles.get("drying")?.map((note) => note.number)).toEqual([3]);
    expect(sheetNotes(held).map((note) => note.number)).toEqual([2]);
  });

  test("reads as the value stated, and why it was held back by its kind", () => {
    expect(stated(modulus, propertyName)).toBe("Tensile modulus (Z) 1230 ± 1430 MPa");
    expect(stated(bed, propertyName)).toBe("Bed 160 °C");
    expect(stated(erratum({ direction: "XY", value: null }), propertyName)).toBe("Tensile modulus (X-Y)");
    expect(why(modulus)).toBe("The catalog doubts it: its reader doubts the pieces were printed.");
    expect(why(bed)).toBe("It failed one of the catalog's checks: 160 is outside 0 to 150.");
    expect(why(unplaced)).toBe("A catalog rule leaves it out: a bound, not one exact result.");
    const sheet = { property: null, direction: null, value: null, plus_minus: null, unit: null, quote: null };
    expect(why(erratum({ ...sheet, kind: "not_fetched", reason: "not fetched: HTTP 404; the values are kept" }))).toBe(
      "The catalog could not fetch the sheet: HTTP 404; the values are kept.",
    );
    expect(why(erratum({ ...sheet, kind: "not_read", reason: "not read: no table" }))).toBe(
      "The catalog could not read the sheet: no table.",
    );
    expect(why(erratum({ ...sheet, kind: "sheet_held_back", reason: "its columns are not one material" }))).toBe(
      "The catalog holds back the whole sheet: its columns are not one material.",
    );
  });

  test("a property with only held-back values gets a row in its group, marked where it was stated", () => {
    const held = heldBack([
      modulus,
      erratum({ property: "elongation_at_break", direction: null, unit: "%" }),
      erratum({ property: "melting_temperature", direction: null, unit: "°C" }),
    ]);
    const { mechanical, thermal, other } = groups([], held.notes);
    expect(mechanical.map((row) => [row.property, row.notes.z?.map((note) => note.number)])).toEqual([
      ["tensile_modulus", [1]],
    ]);
    expect(other.map((row) => [row.property, row.notes.name?.map((note) => note.number)])).toEqual([
      ["elongation_at_break", [2]],
    ]);
    expect(thermal.map((row) => row.property)).toEqual(["melting_temperature"]);
  });

  test("an undirected result keeps its row and value when a directed value is held back from it", () => {
    const result = {
      property: "tensile_modulus",
      direction: null,
      value: 2000,
      plus_minus: null,
      low: null,
      high: null,
      approximate: false,
      made: null,
      unit: "MPa",
      standard: null,
      source: "maker" as const,
    };
    const { mechanical, other } = groups([result], heldBack([modulus]).notes);
    expect(mechanical).toEqual([]);
    expect(other.map((row) => [row.property, row.value?.value, row.notes.z?.map((note) => note.number)])).toEqual([
      ["tensile_modulus", 2000, [1]],
    ]);
  });
});
