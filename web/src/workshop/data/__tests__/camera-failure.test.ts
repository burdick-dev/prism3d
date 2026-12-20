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

test("a server error cannot put the player into a client-only state", () => {
  for (const code of ["connecting", "live", "unplayable"]) {
    expect(failedAs(code)).toBe("unreachable");
  }
});
