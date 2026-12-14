import { describe, expect, test } from "bun:test";
import { refillOf, typeLabels } from "../import-refills";

const type = (id: string, name: string) => ({ id, name, empty_grams: 165 });

describe("a refill's spool type", () => {
  test("types of one name read apart, even beside a type already named like a numbered one", () => {
    const types = [type("a", "X"), type("b", "X"), type("c", "X (2)")];
    expect(typeLabels(types).map((each) => each.label)).toEqual(["X", "X (3)", "X (2)"]);
    expect(refillOf("X (2)", types)).toEqual({ id: "c" });
    expect(refillOf("X (3)", types)).toEqual({ id: "b" });
  });
});
