import { describe, expect, test } from "bun:test";
import { listed } from "../../my-spools/__tests__/fixtures";
import { brandsOf } from "../spool-brands";
import type { Group } from "../spools";

/** A group of `spools` spools of `brand`; a custom spool's filament has no catalog id. */
const group = (brand: string, spools: number, custom = false): Group => ({
  filament: { id: custom ? "" : brand, brand, name: "PLA", material: "PLA", diameters: [1.75], drying: null },
  spools: Array.from({ length: spools }, (_, index) => listed(`B${index + 2}ACK`, "Black")),
});

describe("the brands of your spools", () => {
  test("a brand reads as most of its spools spell it", () => {
    expect(brandsOf([group("eSUN", 1), group("eSun", 2, true)])).toEqual(["eSun"]);
  });

  test("on a tie it reads as the catalog spells it, else first by name", () => {
    expect(brandsOf([group("Elegoo", 1, true), group("ELEGOO", 1)])).toEqual(["ELEGOO"]);
    expect(brandsOf([group("Sunlu", 1, true), group("sunlu", 1, true)])).toEqual(["sunlu"]);
  });
});
