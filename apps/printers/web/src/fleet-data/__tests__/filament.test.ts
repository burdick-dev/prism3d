import { describe, expect, test } from "bun:test";
import { filamentRows, filamentSummary, filamentTitle, slotPlace, textOn } from "../filament";
import type { Slot } from "../printers";

const cobalt: Slot = {
  index: 1,
  loaded: true,
  material: "PLA",
  color: "#0056B8",
  unit: 0,
  remaining: 94,
  filament: {
    name: "PLA Basic",
    color_name: "Cobalt Blue",
    id: "GFA00",
    nozzle_min: 190,
    nozzle_max: 230,
    k: 0.02,
    brand: "Bambu Lab",
    bed_min: 35,
    bed_max: 45,
    density: 1.24,
    cataloged: true,
  },
};

describe("filament details", () => {
  test("list what is known, in order, with units", () => {
    expect(filamentRows(cobalt)).toEqual([
      ["Material", "PLA Basic"],
      ["Color", "#0056B8"],
      ["Nozzle", "190–230°"],
      ["Bed", "35–45°"],
      ["Density", "1.24 g/cm³"],
      ["Pressure advance (K)", "0.020"],
    ]);
  });

  test("leave out what a slot does not report", () => {
    const plain: Slot = { index: 2, loaded: true, material: "PETG", color: null };
    expect(filamentRows(plain)).toEqual([["Material", "PETG"]]);
    expect(filamentTitle(plain)).toBe("PETG");
    expect(filamentTitle(cobalt)).toBe("Cobalt Blue");
  });

  test("name a support by the material it supports", () => {
    const support: Slot = { index: 3, loaded: true, material: "PLA-S", color: null };
    expect(filamentRows(support)).toEqual([["Material", "PLA Support"]]);
    expect(filamentTitle(support)).toBe("PLA Support");
    expect(filamentSummary(support)).toBe("PLA Support");
  });

  test("put light text on dark colors and dark text on light ones", () => {
    expect(textOn("#0056B8")).toBe("light");
    expect(textOn("#F2F2F2")).toBe("dark");
    expect(textOn(null)).toBe("dark");
  });

  test("choose the text by contrast, so a mid green gets dark text", () => {
    expect(textOn("#00AA00")).toBe("dark");
    expect(textOn("#111111")).toBe("light");
  });

  test("sum up the filament for a screen reader", () => {
    expect(filamentSummary(cobalt)).toBe("Cobalt Blue, PLA Basic, Bambu Lab, 94% left");
    expect(filamentSummary({ index: 1, loaded: true, material: "PETG", color: null })).toBe("PETG");
  });

  test("say where the slot is", () => {
    expect(slotPlace(cobalt, "AMS 1")).toBe("Slot 1 · AMS 1");
    expect(slotPlace({ ...cobalt, unit: undefined }, undefined)).toBe("Slot 1");
    expect(slotPlace({ ...cobalt, external: true }, undefined)).toBe("External 1");
  });
});
