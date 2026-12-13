import { describe, expect, test } from "bun:test";
import { polyterra } from "../../__tests__/fixtures";
import { amount, blank, request, withBoughtAs } from "../form";

const black = polyterra.filament.colors[0];
if (!black) throw new Error("the fixture has a color");

describe("the Add a spool form", () => {
  test("reads a weight or price as typed, with its unit or thousands commas", () => {
    expect(amount("1000 g", "g")).toBe(1000);
    expect(amount("1,000", "g")).toBe(1000);
    expect(amount("$24.99", "$")).toBe(24.99);
    expect(amount("  ", "$")).toBeNull();
  });

  test("sends the size sold the way the spool was bought, or none", () => {
    const [spool] = black.sizes;
    if (!spool) throw new Error("the fixture has a size");
    const color = { ...black, sizes: [spool, { ...spool, refill: true, empty_spool_weight: null }] };
    const refill = withBoughtAs(blank(color), color, "refill");
    expect(refill.size).toBe(1);
    expect(request(refill, color)).toMatchObject({ ok: true, body: { size: { weight: 1000, refill: true } } });
    const spoolOnly = { ...black, sizes: [spool] };
    const sent = request(withBoughtAs(blank(spoolOnly), spoolOnly, "refill"), spoolOnly);
    if (!sent.ok) throw new Error(`refused: ${sent.error}`);
    expect("size" in sent.body).toBe(false);
  });

  test("refuses a number it would otherwise misread", () => {
    for (const typed of ["-500", "1e3", "abc", "10 kg"]) expect(amount(typed, "g")).toBeNaN();
    expect(request({ ...blank(black), starting: "-500" }, black)).toEqual({
      ok: false,
      error: "Enter the starting weight in grams.",
    });
    expect(request({ ...blank(black), price: "about twenty" }, black)).toEqual({
      ok: false,
      error: "Enter the price as a number, such as 24.99.",
    });
  });
});
