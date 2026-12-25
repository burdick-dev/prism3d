import { expect, test } from "bun:test";
import { docsPath, sitePath } from "../../src/help/addresses";

test("public docs and site-only pages keep anchors after the directory slash", () => {
  expect(docsPath("filament.find-spool")).toBe("/docs/filament/find-spool/");
  expect(docsPath("printers.fleet", "check-an-offline-printer")).toBe("/docs/printers/fleet/#check-an-offline-printer");
  expect(sitePath("tutorials/first-print")).toBe("/tutorials/first-print/");
  expect(sitePath("tutorials/first-print#tools")).toBe("/tutorials/first-print/#tools");
});
