import { expect, test } from "bun:test";
import { gridSlots } from "../masonry";

test("mixed-height cards fill the shortest column, with the leftmost on ties", () => {
  expect(gridSlots([300, 100, 200, 50], 2, 20)).toEqual([
    { gridColumn: "1", gridRow: "1 / span 300" },
    { gridColumn: "2", gridRow: "1 / span 100" },
    { gridColumn: "2", gridRow: "121 / span 200" },
    { gridColumn: "1", gridRow: "321 / span 50" },
  ]);
});

test("a one-column gallery clears its previous explicit rows", () => {
  expect(gridSlots([300, 100], 1, 20)).toEqual([
    { gridColumn: "", gridRow: "" },
    { gridColumn: "", gridRow: "" },
  ]);
});
