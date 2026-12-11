import { describe, expect, test } from "bun:test";
import { polyterra } from "../../__tests__/fixtures";
import { amount, blank, request } from "../form";

const black = polyterra.filament.colours[0];
if (!black) throw new Error("the fixture has a colour");

describe("the Add a spool form", () => {
  test("reads a weight or price as typed, with its unit or thousands commas", () => {
    expect(amount("1000 g", "g")).toBe(1000);
    expect(amount("1,000", "g")).toBe(1000);
    expect(amount("$24.99", "$")).toBe(24.99);
    expect(amount("  ", "$")).toBeNull();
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
