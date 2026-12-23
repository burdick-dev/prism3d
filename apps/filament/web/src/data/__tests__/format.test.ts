import { describe, expect, test } from "bun:test";
import { filtersFrom, type Sources, searchOf } from "../catalog";
import {
  counted,
  day,
  degrees,
  drying,
  fullness,
  grams,
  meters,
  money,
  resultAmount,
  sourceLine,
  span,
  summary,
  swatchFill,
  weight,
} from "../format";

describe("a catalog value as the page reads it", () => {
  test("a temperature range reads as its ends, one end, or a dash", () => {
    expect(degrees({ min: 190, max: 230 })).toBe("190–230°");
    expect(degrees({ min: null, max: 230 })).toBe("230°");
    expect(span({ min: 60, max: 60 })).toBe("60");
    expect(degrees({ min: null, max: null })).toBe("—");
    expect(degrees(null)).toBe("—");
  });

  test("a data sheet result reads as its value, its range or bound, marked when approximate, or a dash", () => {
    const exact = { value: 52, low: null, high: null, approximate: false };
    expect(resultAmount(exact)).toBe("52");
    expect(resultAmount({ ...exact, approximate: true })).toBe("~52");
    expect(resultAmount({ ...exact, value: null, low: 30, high: 36 })).toBe("30–36");
    expect(resultAmount({ ...exact, value: null, low: 30 })).toBe("≥ 30");
    expect(resultAmount({ ...exact, value: null, high: 35 })).toBe("≤ 35");
    expect(resultAmount({ ...exact, value: null, approximate: true })).toBe("—");
  });

  test("drying reads as its temperature and hours, either alone, or a dash", () => {
    expect(drying({ temperature: 55, hours: 6 })).toBe("55° · 6 h");
    expect(drying({ temperature: null, hours: 8 })).toBe("8 h");
    expect(drying(null)).toBe("—");
  });

  test("sizes and counts read the way a person says them", () => {
    expect(weight(1000)).toBe("1 kg");
    expect(weight(2500)).toBe("2.5 kg");
    expect(weight(145)).toBe("145 g");
    expect(counted(1, "spool", "spools")).toBe("1 spool");
    expect(counted(2285, "filament", "filaments")).toBe("2,285 filaments");
    expect(summary("PLA", [1.75], 28)).toBe("PLA · 1.75 mm · 28 colors");
    expect(summary("PETG", [1.75, 2.85], 1)).toBe("PETG · 1.75 / 2.85 mm · 1 color");
  });

  test("a multicolor swatch shows each of its colors; an unknown color has no fill", () => {
    expect(swatchFill("ff0000")).toBe("#ff0000");
    expect(swatchFill("#ff0000", ["#ff0000", "#0000ff"])).toBe("conic-gradient(#ff0000, #0000ff)");
    expect(swatchFill(null)).toBeUndefined();
  });

  test("a source names its catalog; one a spool copied from an older catalog keeps its id", () => {
    expect(sourceLine({ hex: "openprinttag" }, "hex")).toBe("OpenPrintTag");
    expect(sourceLine({}, "hex")).toBe("No catalog has it");
    // FilamentColors.xyz was retired; a spool's copy taken before can still name it.
    expect(sourceLine({ hex: "filamentcolors" } as unknown as Sources, "hex")).toBe("filamentcolors");
  });
});

describe("a material's name", () => {
  test("a filament's summary names a support by the material it supports", () => {
    expect(summary("ABS-S", [1.75], 1)).toBe("ABS Support · 1.75 mm · 1 color");
  });
});

describe("the catalog's address", () => {
  test("a plain catalog has no query, and every filter survives the round trip", () => {
    expect(searchOf(filtersFrom(""))).toBe("");
    const search = "?q=silk+pla&material=PLA&brand=bambu_lab&color=red&trait=silk&owned=true";
    expect(searchOf(filtersFrom(search))).toBe(search);
  });

  test("an unknown color family and a search of only spaces are dropped", () => {
    expect(filtersFrom("?color=mauve").color).toBeNull();
    expect(searchOf(filtersFrom("?q=++"))).toBe("");
  });

  test("the next page is asked for by its offset", () => {
    expect(searchOf(filtersFrom("?material=PLA"), 48)).toBe("?material=PLA&offset=48");
  });
});

describe("spool values", () => {
  test("weights, fullness and money read as the spool pages show them", () => {
    expect(grams(640)).toBe("640 g");
    expect(grams(1234.5)).toBe("1,235 g");
    expect(fullness(640, 1000)).toBe(0.64);
    expect(fullness(1100, 1000)).toBe(1);
    expect(fullness(5, 0)).toBe(0);
    expect(money(24.99, "USD")).toBe("$24.99");
    expect(money(24.99, "ZZ")).toBe("24.99 ZZ");
    expect(day("2026-12-01")).toBe("Dec 1, 2026");
    expect(day("2026-12-11T09:18:00Z")).toBe("Dec 11, 2026");
  });

  test("length left comes from the weight, the density and the diameter", () => {
    expect(Math.round(meters(640, 1.32, 1.75) ?? 0)).toBe(202);
    expect(meters(640, null, 1.75)).toBeNull();
  });
});
