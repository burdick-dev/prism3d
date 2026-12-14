import { describe, expect, test } from "bun:test";
import { previewHref } from "../new-label";

describe("the address of a new spool's label", () => {
  test("names the color, the spool it is like, the grams and the place it goes in", () => {
    expect(previewHref({ color: "red", like: "D4GKR" }, 750, "shelf-1")).toBe(
      "/api/filament/labels/new/spool.png?color=red&like=D4GKR&grams=750&place=shelf-1",
    );
  });

  test("leaves out what the form does not have yet", () => {
    expect(previewHref({ color: "red" }, Number.NaN)).toBe("/api/filament/labels/new/spool.png?color=red");
    const custom = { from: null, values: { brand: "Acme" } };
    expect(previewHref({ custom }, null, null)).toBe(
      `/api/filament/labels/new/spool.png?${new URLSearchParams({ custom: JSON.stringify(custom) })}`,
    );
  });
});
