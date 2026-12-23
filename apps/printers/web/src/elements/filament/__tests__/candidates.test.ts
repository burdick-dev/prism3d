import { expect, test } from "bun:test";
import { candidatesOf, colorDistance, matches, type Stock, searched } from "../candidates";

const yellow = "#F8F81C";
function stock(code: string, material: string | null, hex: string | null, name = "Bambu Lab PLA Matte Orange"): Stock {
  return { code, material, hex, name, grams: 800 };
}

test("suggests similar colors within a material family and leaves unknown materials out of suggestions", () => {
  const found = candidatesOf(
    [
      stock("PETG1", "PETG", yellow),
      stock("FAR01", "PLA Matte", "#0000FF"),
      stock("NEAR1", "PLA Matte", "#F0F020"),
      stock("ODD01", null, null, "Spool"),
    ],
    { material: "PLA", color: yellow },
  );
  expect(found[0]?.code).toBe("NEAR1");
  expect(found.filter(matches).map(({ code }) => code)).toEqual(["NEAR1"]);
  expect(
    candidatesOf(found, { material: "PLA", color: null })
      .filter(matches)
      .map(({ code }) => code)
      .sort(),
  ).toEqual(["FAR01", "NEAR1"]);
  expect(
    candidatesOf(found, { material: null, color: null })
      .filter(matches)
      .map(({ code }) => code)
      .sort(),
  ).toEqual(["FAR01", "NEAR1", "PETG1"]);
});

test("a support material is its own family, not the material it supports", () => {
  const found = [stock("PLA01", "PLA", yellow), stock("SUP01", "PLA-S", yellow)];
  const matching = (material: string) =>
    candidatesOf(found, { material, color: yellow })
      .filter(matches)
      .map(({ code }) => code);
  expect(matching("PLA-S")).toEqual(["SUP01"]);
  expect(matching("PLA")).toEqual(["PLA01"]);
});

test("measures the color distance on a zero-to-one scale, not guessing when either is unknown", () => {
  expect(colorDistance("#FF8800", "#ff8800")).toBe(0);
  expect(colorDistance("#000000", "#FFFFFF")).toBeCloseTo(1);
  expect(colorDistance(null, "#FFFFFF")).toBeNull();
  expect(colorDistance("orange", "#FFFFFF")).toBeNull();
});

test("search matches every word in any order across the name and code", () => {
  const spool = { name: "Bambu Lab PLA Basic Black", code: "4RNPP" };
  expect(searched("bambu black", spool)).toBe(true);
  expect(searched("4rnpp", spool)).toBe(true);
  expect(searched("bambu green", spool)).toBe(false);
  expect(searched("  ", spool)).toBe(true);
});
