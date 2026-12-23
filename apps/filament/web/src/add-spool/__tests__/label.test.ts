import { expect, test } from "bun:test";
import { previewHref } from "../label";

test("new spool label addresses name the color, copy, weight and place", () => {
  expect(previewHref({ color: "red", like: "D4GKR" }, 750, "shelf-1")).toBe(
    "/api/filament/labels/new/spool.png?color=red&like=D4GKR&grams=750&place=shelf-1",
  );
});

test("new spool labels omit missing data and carry custom values", () => {
  expect(previewHref({ color: "red" }, Number.NaN)).toBe("/api/filament/labels/new/spool.png?color=red");
  const custom = { from: null, values: { brand: "Acme" } };
  expect(previewHref({ custom }, null)).toBe(
    `/api/filament/labels/new/spool.png?${new URLSearchParams({ custom: JSON.stringify(custom) })}`,
  );
});
