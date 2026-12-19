import { describe, expect, test } from "bun:test";
import { leftAfter, movingRows, needsReplacement, replacements } from "../deleting";
import type { UsedUpSpool } from "../spool-changes";
import type { ListedSpool, Shelf } from "../spools";

const color = (name: string) => ({ id: name, name, hex: null, hexes: [], transmission_distance: null });

const listed = (code: string, remaining: number): ListedSpool => ({
  id: code,
  code,
  color: color("Orange"),
  place: null,
  remaining_grams: remaining,
  starting_grams: 1000,
  running_low: false,
  seller: null,
  order_number: null,
});

const shelf: Shelf = {
  attribution: null,
  counts: { spools: 2, in_printers: 0, drying: 0, running_low: 0, used_up: 1, on_order: 0 },
  groups: [{ filament: null, spools: [listed("B3XR9", 640), listed("R4T9X", 860)] }],
};

const usedUp = [{ ...listed("K7Q2M", 0), color: null, archived_at: "2026-11-28" }] as unknown as UsedUpSpool[];

describe("deleting a spool with a replacement", () => {
  test("only prints or drying need a replacement; tags alone do not", () => {
    expect(needsReplacement({ prints: 0, grams: 0, drying_runs: 0, tags: 2 })).toBe(false);
    expect(needsReplacement({ prints: 1, grams: 0, drying_runs: 0, tags: 0 })).toBe(true);
    expect(needsReplacement({ prints: 0, grams: 0, drying_runs: 1, tags: 0 })).toBe(true);
  });

  test("what moves names each kind it has, and leaves out the rest", () => {
    expect(movingRows({ prints: 3, grams: 140.2, drying_runs: 1, tags: 1 })).toEqual([
      ["Prints", "3 prints, 140 g"],
      ["Drying runs", "1"],
      ["Tags", "1 tag"],
    ]);
    expect(movingRows({ prints: 1, grams: 0, drying_runs: 0, tags: 0 })).toEqual([["Prints", "1 print, 0 g"]]);
  });

  test("any other spool in stock or used up can replace it", () => {
    const options = replacements(shelf, usedUp, "B3XR9");
    expect(options.map((option) => option.text)).toEqual([
      "Orange · R4T9X · 860 g left",
      "Unknown color · K7Q2M · 0 g left · used up",
    ]);
    expect(replacements(null, null, "B3XR9")).toEqual([]);
  });

  test("the replacement keeps at least 0 g", () => {
    const [r4t9x] = replacements(shelf, null, "B3XR9");
    if (!r4t9x) throw new Error("no replacement");
    expect(leftAfter(r4t9x, 140)).toBe(720);
    expect(leftAfter(r4t9x, 2000)).toBe(0);
  });
});
