import { describe, expect, test } from "bun:test";
import { filtersFrom, searchOf } from "../catalogue";
import {
  counted,
  day,
  degrees,
  drying,
  fullness,
  grams,
  metres,
  money,
  span,
  summary,
  swatchFill,
  weight,
} from "../format";

describe("a catalogue value as the page reads it", () => {
  test("a temperature range reads as its ends, one end, or a dash", () => {
    expect(degrees({ min: 190, max: 230 })).toBe("190–230°");
    expect(degrees({ min: null, max: 230 })).toBe("230°");
    expect(span({ min: 60, max: 60 })).toBe("60");
    expect(degrees({ min: null, max: null })).toBe("—");
    expect(degrees(null)).toBe("—");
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
    expect(summary("PLA", [1.75], 28)).toBe("PLA · 1.75 mm · 28 colours");
    expect(summary("PETG", [1.75, 2.85], 1)).toBe("PETG · 1.75 / 2.85 mm · 1 colour");
  });

  test("a multicolour swatch shows each of its colours; an unknown colour has no fill", () => {
    expect(swatchFill("ff0000")).toBe("#ff0000");
    expect(swatchFill("#ff0000", ["#ff0000", "#0000ff"])).toBe("conic-gradient(#ff0000, #0000ff)");
    expect(swatchFill(null)).toBeUndefined();
  });
});

describe("the catalogue's address", () => {
  test("a plain catalogue has no query, and every filter survives the round trip", () => {
    expect(searchOf(filtersFrom(""))).toBe("");
    const search = "?q=silk+pla&material=PLA&brand=bambu_lab&colour=red&trait=silk&owned=true";
    expect(searchOf(filtersFrom(search))).toBe(search);
  });

  test("an unknown colour family and a search of only spaces are dropped", () => {
    expect(filtersFrom("?colour=mauve").colour).toBeNull();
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
    expect(day("2026-12-01")).toBe("1 Dec 2026");
    expect(day("2026-12-11T09:18:00Z")).toBe("11 Dec 2026");
  });

  test("length left comes from the weight, the density and the diameter", () => {
    expect(Math.round(metres(640, 1.32, 1.75) ?? 0)).toBe(202);
    expect(metres(640, null, 1.75)).toBeNull();
  });
});
