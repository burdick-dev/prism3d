import { describe, expect, test } from "bun:test";
import { defaultLabel, isUnusual, type TypeValue } from "../filament-type";

const nozzle: TypeValue = {
  default: { min: 190, max: 220 },
  usual: { min: 190, max: 230 },
  from_type: { id: "pla", name: "PLA" },
  source: "table",
  url: "https://example.com/pla-guide",
  count: null,
};

describe("a filament type's value", () => {
  test("is labelled with the type it was taken for", () => {
    expect(defaultLabel({ ...nozzle, from_type: { id: "pla", name: "PLA" } })).toBe("default for PLA");
  });

  test("marks a maker's value or range with an end outside the usual range", () => {
    expect(isUnusual({ min: 190, max: 230 }, nozzle)).toBe(false);
    expect(isUnusual({ min: 180, max: 220 }, nozzle)).toBe(true);
    expect(isUnusual({ min: null, max: 260 }, nozzle)).toBe(true);
    expect(isUnusual(200, nozzle)).toBe(false);
    expect(isUnusual(240, nozzle)).toBe(true);
    expect(isUnusual(240, { ...nozzle, usual: { min: 190, max: null } })).toBe(false);
  });

  test("marks nothing without a usual range or a value", () => {
    expect(isUnusual(500, { ...nozzle, usual: null })).toBe(false);
    expect(isUnusual(500, undefined)).toBe(false);
    expect(isUnusual(null, nozzle)).toBe(false);
  });
});
