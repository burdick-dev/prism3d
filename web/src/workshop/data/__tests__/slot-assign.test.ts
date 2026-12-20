import { afterEach, describe, expect, test } from "bun:test";
import { fakeApi, resetFakeApi } from "../../../__tests__/fake-api";
import { searched } from "../../../spool-search";
import { assignSpool, candidatesOf } from "../slot-assign";
import { colorDistance, matches } from "../slot-match";

const spool = (code: string, kind: string | null, hex: string | null, grams = 800) => ({
  code,
  color: { name: "Orange", hex, hexes: [] },
  place: kind ? { kind } : null,
  remaining_grams: grams,
});

const yellow = "#F8F81C";

describe("the spools that can go in a slot", () => {
  const groups = [
    { filament: { brand: "Acme", name: "PETG Basic", material: "PETG" }, spools: [spool("PETG1", "shelf", yellow)] },
    {
      filament: { brand: "Bambu Lab", name: "PLA Matte", material: "PLA Matte" },
      spools: [
        spool("NEAR1", null, "#F0F020"),
        spool("FAR01", null, "#0000FF"),
        spool("PLA02", "ams", yellow),
        spool("PLA03", "external", yellow),
        spool("PLA04", "shelf", yellow, 0),
      ],
    },
    { filament: null, spools: [{ code: "ODD01", color: null, place: null, remaining_grams: 120.4 }] },
  ];
  const slot = { material: "PLA", color: yellow };

  test("leave out spools in a printer and used up ones", () => {
    expect(candidatesOf(groups, slot).map((candidate) => candidate.code)).toHaveLength(4);
    expect(candidatesOf(groups, slot).map((candidate) => candidate.code)).not.toContain("PLA02");
    expect(candidatesOf(groups, slot).map((candidate) => candidate.code)).not.toContain("PLA04");
  });

  test("put the slot's material in a close color first, and mark only those as matches (a spool with no known material is not one)", () => {
    const found = candidatesOf(groups, slot);
    expect(found[0]?.code).toBe("NEAR1");
    expect(found.filter(matches).map((candidate) => candidate.code)).toEqual(["NEAR1"]);
  });

  test("name a spool by its filament and color, or just Spool", () => {
    const found = candidatesOf(groups, slot);
    expect(found[0]).toMatchObject({ name: "Bambu Lab PLA Matte Orange", grams: 800, hex: "#F0F020" });
    expect(found.find((candidate) => candidate.code === "ODD01")).toMatchObject({ name: "Spool", grams: 120 });
  });

  test("match every spool of a material when the slot reports no color, and every spool with a material when it reports none", () => {
    expect(candidatesOf(groups, { material: "PLA", color: null }).filter(matches)).toHaveLength(2);
    expect(
      candidatesOf(groups, { material: null, color: null })
        .filter(matches)
        .map((candidate) => candidate.code)
        .sort(),
    ).toEqual(["FAR01", "NEAR1", "PETG1"]);
  });
});

describe("a support slot", () => {
  const groups = [
    { filament: { brand: "Bambu Lab", name: "PLA Basic", material: "PLA" }, spools: [spool("PLA01", "shelf", yellow)] },
    {
      filament: { brand: "Bambu Lab", name: "Support for PLA", material: "PLA-S" },
      spools: [spool("SUP01", "shelf", yellow)],
    },
  ];
  const codes = (material: string) =>
    candidatesOf(groups, { material, color: yellow })
      .filter(matches)
      .map((candidate) => candidate.code);

  test("matches only spools of its support, and a slot of the material it supports none of them", () => {
    expect(codes("PLA-S")).toEqual(["SUP01"]);
    expect(codes("PLA")).toEqual(["PLA01"]);
  });
});

describe("color distance and search", () => {
  test("are 0 for the same color, 1 across black and white, and unknown without a color", () => {
    expect(colorDistance("#FF8800", "#ff8800")).toBe(0);
    expect(colorDistance("#000000", "#FFFFFF")).toBeCloseTo(1);
    expect(colorDistance(null, "#FFFFFF")).toBeNull();
    expect(colorDistance("orange", "#FFFFFF")).toBeNull();
  });

  test("a search needs every word somewhere in the fields", () => {
    expect(searched("bambu black", "Bambu Lab PLA Basic Black", "4RNPP")).toBe(true);
    expect(searched("4rnpp", "Bambu Lab PLA Basic Black", "4RNPP")).toBe(true);
    expect(searched("bambu green", "Bambu Lab PLA Basic Black", "4RNPP")).toBe(false);
    expect(searched("  ", "anything")).toBe(true);
  });
});

describe("assigning a spool to a slot", () => {
  afterEach(resetFakeApi);
  const path = "PUT /api/filament/spools/YEL01/place";
  const external = { code: "EXL", name: "External left", position: null };

  test("an external holder is sent without a position, and a refusal reads as the service says", async () => {
    const api = fakeApi({ [path]: { status: 422, body: { error: "No place has that code." } } });
    expect(await assignSpool("YEL01", external)).toBe("No place has that code.");
    expect(api.sent("PUT", "/api/filament/spools/YEL01/place")[0]?.body).toEqual({ place: "EXL" });
  });

  test("a request that never arrives, or an answer with no words, reads as one that could not be assigned", async () => {
    fakeApi({
      [path]: () => {
        throw new TypeError("offline");
      },
    });
    expect(await assignSpool("YEL01", external)).toBe("The spool could not be assigned.");
    fakeApi({ [path]: { status: 500 } });
    expect(await assignSpool("YEL01", external)).toBe("The spool could not be assigned.");
  });
});
