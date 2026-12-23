import { describe, expect, test } from "bun:test";
import { isSupport, materialName } from "../src/material";

describe("a material's name", () => {
  test("a support code reads as the material it supports", () => {
    expect(materialName("PLA-S")).toBe("PLA Support");
    expect(materialName("PA12-S")).toBe("PA12 Support");
    expect(materialName("PLA")).toBe("PLA");
    expect(materialName("PLA-CF")).toBe("PLA-CF");
    expect(materialName("-S")).toBe("-S");
  });

  test("only a support's code is a support", () => {
    expect(isSupport("PLA-S")).toBe(true);
    expect(isSupport(" PA-S ")).toBe(true);
    expect(isSupport("PLA")).toBe(false);
    expect(isSupport("PLA-CF")).toBe(false);
    expect(isSupport("-S")).toBe(false);
  });
});
