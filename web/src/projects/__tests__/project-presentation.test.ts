import { expect, test } from "bun:test";
import { projectSize, projectSource } from "../data/project-presentation";

test("a saved MyMiniFactory listing keeps its original web link", () => {
  const href = "https://www.myminifactory.com/object/42";
  expect(projectSource(href)).toEqual({ name: "MyMiniFactory", href });
});

test("a saved Snapmaker Space listing keeps its source URL without relabeling other Snapmaker sites", () => {
  const href = "https://space.snapmaker.com/en/models/42";
  expect(projectSource(href)).toEqual({ name: "Snapmaker Space", href });
  expect(projectSource("https://shop.snapmaker.com/products/42").name).toBe("shop.snapmaker.com");
});

test.each([
  [999, "999 B"],
  [1_000, "1 kB"],
  [12_400, "12.4 kB"],
] as const)("formats a small 3MF file of %i bytes as %s", (bytes, label) => {
  expect(projectSize(bytes)).toBe(label);
});
