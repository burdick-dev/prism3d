import { describe, expect, test } from "bun:test";
import { codesText } from "../../data/spool-names";
import { labelOf, valueText } from "../link-values";

describe("how Link to the catalog names and shows values", () => {
  test("values read as Edit filament and the filament and color pages show them", () => {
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
  });

  test("a data sheet result is named by its property and direction", () => {
    expect(labelOf("datasheet.tensile_strength.XY")).toBe("Tensile strength, X-Y");
    expect(valueText("datasheet.impact_strength.-", { value: 4.2, unit: "kJ/m2" })).toBe("4.2 kJ/m²");
  });

  test("spools are listed by code", () => {
    expect(codesText(["N5RKA"])).toBe("N5RKA");
    expect(codesText(["N5RKA", "Q5DMX"])).toBe("N5RKA and Q5DMX");
    expect(codesText(["N5RKA", "Q5DMX", "T6WAE"])).toBe("N5RKA, Q5DMX and T6WAE");
  });
});
