import { describe, expect, test } from "bun:test";
import { historyLine, historyLines } from "../history";
import type { SpoolEvent } from "../spools";

const at = "2026-11-28T10:00:00Z";
const event = (kind: SpoolEvent["kind"], detail: Record<string, unknown>): SpoolEvent => ({ kind, detail, at });

describe("a spool's history", () => {
  test("each change reads as a title and what it was", () => {
    expect(
      historyLine(
        event("added", { grams: 1000, bought_as: "refill", price: 18.99, currency: "USD", seller: "Bambu Lab" }),
      ),
    ).toEqual({
      title: "Added from the catalogue",
      detail: "28 Nov 2026 · 1,000 g refill · $18.99 from Bambu Lab",
    });
    expect(historyLine(event("weighed", { from: 682, to: 640 })).title).toBe("Weight 682 → 640 g");
    expect(historyLine(event("edited", { seller: {}, price: {} })).detail).toBe("28 Nov 2026 · seller, price");
    expect(historyLine(event("holder", { from: null, to: { name: "Bambu reusable", grams: 250 } }))).toEqual({
      title: "Put on Bambu reusable",
      detail: "28 Nov 2026 · 250 g empty",
    });
    expect(
      historyLine(event("holder", { from: { name: null, grams: 145 }, to: { name: "Sunlu", grams: 165 } })).title,
    ).toBe("Moved from its own spool to Sunlu");
    expect(historyLine(event("used_up", { from: 12, cause: "weighed", tags_released: 1 })).detail).toBe(
      "28 Nov 2026 · weight reached 0 g · tags released",
    );
    expect(historyLine(event("archived", { reason: "given_away", grams: 640, tags_released: 0 }))).toEqual({
      title: "Archived: given away",
      detail: "28 Nov 2026 · 640 g left",
    });
    expect(historyLine(event("restored", { grams: 200 })).title).toBe("Not used up after all");
    expect(historyLine(event("moved", { from: "Sunlu dryer", to: "Shelf A › Dry box 1" })).title).toBe(
      "Moved Sunlu dryer → Shelf A › Dry box 1",
    );
    expect(historyLine(event("moved", { from: null, to: "Shelf A" })).title).toBe("Moved not placed → Shelf A");
  });

  test("the newest change comes first", () => {
    const lines = historyLines([event("added", { grams: 1000 }), event("restored", { grams: 200 })]);
    expect(lines.map((line) => line.title)).toEqual(["Not used up after all", "Added from the catalogue"]);
  });
});
