import { expect, test } from "bun:test";
import { docsPath, helpHref, sitePath } from "../../src/help/addresses";

test("installed help keeps the section under the current ingress prefix", () => {
  const page = document.implementation.createHTMLDocument();
  page.documentElement.dataset["filamentHost"] = "home-assistant";
  page.documentElement.dataset["ingressPath"] = "/api/hassio_ingress/fixture";
  expect(helpHref("projects.project-configuration", "protected-history", page)).toBe(
    "/api/hassio_ingress/fixture/help/projects/project-configuration#protected-history",
  );
});

test("public docs and site-only pages keep anchors after the directory slash", () => {
  expect(docsPath("filament.find-spool")).toBe("/docs/filament/find-spool/");
  expect(docsPath("printers.fleet", "check-an-offline-printer")).toBe("/docs/printers/fleet/#check-an-offline-printer");
  expect(sitePath("tutorials/first-print")).toBe("/tutorials/first-print/");
  expect(sitePath("tutorials/first-print#tools")).toBe("/tutorials/first-print/#tools");
});
