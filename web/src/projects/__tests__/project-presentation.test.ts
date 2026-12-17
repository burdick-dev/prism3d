import { expect, test } from "bun:test";
import { projectSize } from "../data/project-presentation";

test.each([
  [999, "999 B"],
  [1_000, "1 kB"],
  [12_400, "12.4 kB"],
] as const)("formats a small 3MF file of %i bytes as %s", (bytes, label) => {
  expect(projectSize(bytes)).toBe(label);
});
