import { describe, expect, test } from "bun:test";
import { candidatesOf } from "../slot-assign";

const spool = (code: string, kind: string | null, grams = 800) => ({
  code,
  color: { name: "Orange" },
  place: kind ? { kind } : null,
  remaining_grams: grams,
});

describe("the spools that can go in a slot", () => {
  const groups = [
    { filament: { brand: "Acme", name: "PETG Basic", material: "PETG" }, spools: [spool("PETG1", "shelf")] },
    {
      filament: { brand: "Bambu Lab", name: "PLA Matte", material: "PLA Matte" },
      spools: [spool("PLA01", null), spool("PLA02", "ams"), spool("PLA03", "external"), spool("PLA04", "shelf", 0)],
    },
    { filament: null, spools: [{ code: "ODD01", color: null, place: null, remaining_grams: 120.4 }] },
  ];

  test("leave out spools in a printer and used up ones, and list the slot's material first", () => {
    expect(candidatesOf(groups, "PLA").map((candidate) => candidate.code)).toEqual(["PLA01", "PETG1", "ODD01"]);
  });

  test("name a spool by its filament and color, or just Spool", () => {
    const [first, , last] = candidatesOf(groups, "PLA");
    expect(first).toEqual({ code: "PLA01", name: "Bambu Lab PLA Matte Orange", grams: 800, sameMaterial: true });
    expect(last).toEqual({ code: "ODD01", name: "Spool", grams: 120, sameMaterial: false });
  });

  test("put none first when the slot reports no material", () => {
    expect(candidatesOf(groups, null).map((candidate) => candidate.sameMaterial)).toEqual([false, false, false]);
  });
});
