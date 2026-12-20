import { expect, test } from "bun:test";
import { failedAs } from "../camera-stream";

test("camera failure codes with specific messages keep their identity", () => {
  for (const code of ["unsupported", "page", "liveview", "certificate"] as const) {
    expect(failedAs(code)).toBe(code);
  }
});

test("a camera failure without a recognized code falls back to unreachable", () => {
  expect(failedAs("unknown_failure")).toBe("unreachable");
  expect(failedAs(undefined)).toBe("unreachable");
});
