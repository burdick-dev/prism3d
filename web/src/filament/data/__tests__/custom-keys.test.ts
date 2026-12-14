import { describe, expect, test } from "bun:test";
import { filamentRows } from "../places";
import { colorKey, type Group, groupKey } from "../spools";

const gray = { id: "", name: "Dark Gray", hex: "#4A4A4A", hexes: [], transmission_distance: 3.2 };
const moss = { ...gray, name: "Moss", hex: "#5A6B3A" };
const spool = (code: string, color: typeof gray) => ({
  id: `spool-${code}`,
  code,
  color,
  place: null,
  remaining_grams: 1000,
  starting_grams: 1000,
  running_low: false,
  seller: null,
  order_number: null,
});
const elegoo = { id: "", brand: "ELEGOO", name: "PLA Sparkle", material: "PLA", diameters: [1.75], drying: null };
const custom: Group = { filament: elegoo, spools: [spool("D4GKR", gray), spool("E5NHT", moss)] };

describe("custom spools on lists", () => {
  test("group and color by their own names, as they have no catalog ids", () => {
    expect(groupKey(custom)).toBe("custom ELEGOO PLA Sparkle");
    expect(groupKey({ filament: { ...elegoo, id: "elegoo-pla" }, spools: [] })).toBe("elegoo-pla");
    expect(groupKey({ filament: null, spools: [] })).toBe("unknown");
    expect(colorKey(gray)).toBe("custom Dark Gray #4A4A4A");
    expect(colorKey({ ...gray, id: "aqua" })).toBe("aqua");

    const [row] = filamentRows([custom]);
    expect(row?.key).toBe("custom ELEGOO PLA Sparkle");
    expect(row?.colors.map((color) => color.name)).toEqual(["Dark Gray", "Moss"]);
  });
});
