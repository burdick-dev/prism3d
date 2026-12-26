import { expect, test } from "bun:test";
import { compare, components, reportedValue } from "../figma/compare";

const box = {
  fill: null,
  stroke: "field",
  width: 40,
  height: 24,
  radius: "radius/lg",
  gap: 1,
  padding: ["space/10", 14, "space/10", 14],
};
const actual = {
  width: 42,
  height: 22,
  stroke: "--field",
  fill: "none",
  radius: "10px",
  gap: "1px 1px",
  padding: "10px 14px 10px 14px",
  outline: "0px",
  offset: "0px",
  ring: "none",
  color: "--ink",
  text: "--type-body",
};

test("only fixed dimensions get a two pixel allowance", () => {
  expect(compare(box, actual)).toEqual([]);
  expect(compare(box, { ...actual, height: 21.99, width: 42.01 })).toEqual([
    { property: "width", design: 40, actual: 42.01 },
    { property: "height", design: 24, actual: 21.99 },
  ]);
  expect(compare({ ...box, width: "HUG", height: "FILL" }, { ...actual, width: 400, height: 200 })).toEqual([]);
});

test("even one changed side, gap or corner fails for bound and exceptional sizes", () => {
  expect(compare(box, { ...actual, radius: "9px", gap: "1px 2px", padding: "10px 16px 10px 14px" })).toEqual([
    { property: "radius", design: "10px", actual: "9px" },
    { property: "padding", design: "10px 14px 10px 14px", actual: "10px 16px 10px 14px" },
    { property: "gap", design: "1px 1px", actual: "1px 2px" },
  ]);
});

test.each(["Checkbox", "Fleet status"])("every %s label rejects unbound type", (name) => {
  const variants = components[name];
  if (!variants) throw new Error(`Missing ${name}`);
  for (const [variant, parts] of Object.entries(variants)) {
    const label = parts["label"];
    if (!label) throw new Error(`Missing ${name} ${variant} label`);
    const differences = compare(label, { ...actual, text: "unbound" });
    const text = differences.find(({ property }) => property === "text");
    expect(text?.actual, variant).toBe("unbound");
  }
});

test("only the failed dimension's display value loses platform-specific glyph rounding", () => {
  expect(reportedValue(99.765625)).toBe(99.8);
  expect(reportedValue(99.78125)).toBe(99.8);
  expect(reportedValue("9.765625px")).toBe("9.765625px");
});
