import { describe, expect, test } from "bun:test";
import { pack } from "../src/masonry";

describe("masonry packing", () => {
  test("puts each card under the shortest column, leftmost on a tie, in list order", () => {
    // 300 and 100 start the two columns; 200 goes under the 100, then 50 under the 300.
    expect(pack([300, 100, 200, 50], 2, 20)).toEqual([
      { column: 0, top: 0 },
      { column: 1, top: 0 },
      { column: 1, top: 120 },
      { column: 0, top: 320 },
    ]);
  });

  test("fills three columns before stacking any of them", () => {
    expect(pack([100, 100, 100, 100], 3, 10).map((slot) => slot.column)).toEqual([0, 1, 2, 0]);
  });

  test("stacks everything in one column", () => {
    expect(pack([100, 50], 1, 20)).toEqual([
      { column: 0, top: 0 },
      { column: 0, top: 120 },
    ]);
  });
});

// How the grid places real cards, and follows the window across breakpoints, is in e2e/workshop.spec.ts.
