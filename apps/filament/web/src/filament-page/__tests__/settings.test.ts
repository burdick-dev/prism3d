import { expect, test } from "bun:test";
import { charcoalPage, cotton, polyterra, result } from "../../catalog/__tests__/fixtures";
import { colorMeta, colorStores, colorValues, productNote, rgbOf, traitsOf } from "../../color-page/color-values";
import { dryingOf, rangeOf, summary } from "../../data/format";
import { groups as shelfGroups } from "../../my-spools/__tests__/fixtures";
import { groups, propertyName, reading, resultsFrom } from "../datasheet";
import { sizeNotes } from "../settings";
import { spoolsOf } from "../your-spools";

const color = charcoalPage.color;

test("drying reads as its temperature and hours, either alone, or a dash", () => {
  expect(dryingOf({ temperature: 55, hours: 6 })).toBe("55 °C · 6 h");
  expect(dryingOf({ temperature: 55, hours: null })).toBe("55 °C");
  expect(dryingOf({ temperature: null, hours: 8 })).toBe("8 h");
  expect(dryingOf(null)).toBe("—");
});
test("a range reads with its unit, one end alone, or a dash", () => {
  expect(rangeOf({ min: 80, max: 100 }, "%")).toBe("80–100 %");
  expect(rangeOf({ min: null, max: 60 }, "°C")).toBe("60 °C");
  expect(rangeOf(null, "°C")).toBe("—");
});
test("the summary carries the diameter's tolerance when a catalog has it", () => {
  expect(summary("PLA", [1.75], 28, 0.02)).toBe("PLA · 1.75 mm ± 0.02 · 28 colors");
  expect(summary("PLA", [1.75], 1)).toBe("PLA · 1.75 mm · 1 color");
});
test("a size names the catalog of its empty spool and of its dimensions", () => {
  const [size] = polyterra.filament.sizes;
  expect(size && sizeNotes(size)).toBe(
    "Empty spool 145 g · Open Filament DB · 200 × 67 mm, 53 mm hole · Open Filament DB",
  );
});
test("splits into mechanical results by direction, thermal results, and the rest", () => {
  const { mechanical, thermal, other } = groups([
    result("tensile_strength", "XY", 52, "MPa", { made: "printed" }),
    result("tensile_strength", "Z", 30, "MPa", { made: "printed" }),
    result("impact_strength_notched", "XY", 4.2, "kJ/m2", { made: "printed" }),
    result("vicat_softening", null, 61, "°C"),
    result("water_absorption", null, 0.4, "%"),
  ]);
  expect(
    mechanical.map(({ property, results }) => [propertyName(property), reading(results.xy[0]), reading(results.z[0])]),
  ).toEqual([
    ["Tensile strength", "52 MPa", "30 MPa"],
    ["Charpy impact, notched", "4.2 kJ/m²", "—"],
  ]);
  expect(thermal.map(({ property, results }) => [propertyName(property), results.other.map(reading)])).toEqual([
    ["Vicat softening", ["61 °C"]],
  ]);
  expect(other.map(({ property, results }) => [propertyName(property), results.other.map(reading)])).toEqual([
    ["Water absorption", ["0.4 %"]],
  ]);
});
test("a range, a bound or an approximate value reads as the sheet gives it, with moulded or annealed pieces named", () => {
  const [tensile] = polyterra.filament.datasheet;
  if (!tensile) throw new Error("Expected a tensile fixture");
  const read = (changes: Partial<typeof tensile>) => reading({ ...tensile, ...changes });
  expect(read({ value: null, low: 48, high: 55 })).toBe("48–55 MPa");
  expect(read({ value: null, low: 48 })).toBe("≥ 48 MPa");
  expect(read({ value: null, high: 55 })).toBe("≤ 55 MPa");
  expect(read({ approximate: true })).toBe("~52 MPa");
  expect(read({ made: "moulded" })).toBe("52 MPa (moulded)");
  expect(read({ made: "annealed" })).toBe("52 MPa (annealed)");
  expect(read({ made: "printed" })).toBe("52 MPa");
});
test("a property it has no name for reads as its words", () => {
  expect(propertyName("glass_transition")).toBe("Glass transition");
});
test("names where its results came from: the maker's own sheet, or the catalogs that copied it", () => {
  const filament = polyterra.filament;
  expect(resultsFrom(filament)).toBe("From Polymaker's technical data sheet · Open Filament DB");
  const own = filament.datasheet.map((measurement) => ({ ...measurement, source: "maker" as const }));
  expect(resultsFrom({ ...filament, datasheet: own })).toBe("From Polymaker's own technical data sheet");
  expect(resultsFrom({ ...filament, datasheet: [...own.slice(0, 1), ...filament.datasheet.slice(1)] })).toBe(
    "From Polymaker's technical data sheet · Maker's data sheet and Open Filament DB",
  );
  expect(resultsFrom({ ...filament, datasheet: [] })).toBeNull();
});
test("its codes each name their catalog", () => {
  expect(colorValues(color)).toEqual([
    { label: "RGB", value: "27, 27, 27", source: "From the catalog hex" },
    { label: "Lab", value: "10.2, −0.4, 0.3", source: "OpenPrintTag" },
    { label: "Transmission distance (TD)", value: "1.5", source: "Open Filament DB" },
    { label: "RAL", value: "9004 Signal black", source: "OpenPrintTag" },
    { label: "Pantone", value: "—", source: "No catalog has it" },
    { label: "Traits", value: "Matte", source: "Open Filament DB" },
  ]);
});
test("its traits read as words, not catalog codes", () => {
  expect(traitsOf(["industrially_compostable", "matte"])).toBe("Industrially compostable, matte");
});
test("a color with no traits says none are recorded, by the catalog that lists it", () => {
  expect(colorValues(cotton).at(-1)).toEqual({ label: "Traits", value: "None recorded", source: "Open Filament DB" });
  expect(colorValues(cotton)[2]).toEqual({
    label: "Transmission distance (TD)",
    value: "—",
    source: "No catalog has it",
  });
});
test("RGB comes only from a six-digit hex", () => {
  expect(rgbOf("#5EBDDB")).toBe("94, 189, 219");
  expect(rgbOf("#abc")).toBeNull();
  expect(rgbOf(null)).toBeNull();
});
test("its header line, product note and stores", () => {
  expect(colorMeta(charcoalPage.filament, color, 1)).toBe("PLA · 1.75 mm · #1B1B1B · TD 1.5 · You own 1");
  expect(productNote(color)).toBe(
    "SKU and GTIN from OpenPrintTag and Open Filament DB. Spool 200 × 67 mm with a 53 mm hole, from Open Filament DB.",
  );
  expect(colorStores(color).map((store) => store.store)).toEqual(["Polymaker", "3DJake"]);
});
test("are its group's spools, or only those of one color", () => {
  expect(spoolsOf(shelfGroups, "polymaker-polyterra-pla").map((spool) => spool.code)).toEqual(["K7Q2M", "B3XR9"]);
  expect(spoolsOf(shelfGroups, "polymaker-polyterra-pla", "black").map((spool) => spool.code)).toEqual(["B3XR9"]);
  expect(spoolsOf(shelfGroups, "no-such-filament")).toEqual([]);
});
