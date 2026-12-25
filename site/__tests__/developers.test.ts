import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import "../../shared/web/__tests__/setup.ts";

function page(path: string) {
  const template = document.createElement("template");
  template.innerHTML = readFileSync(join(import.meta.dirname, "../dist/developers", path, "index.html"), "utf8");
  return template.content;
}

test("the reference keeps identical operation IDs separate and resolves inherited parameters", () => {
  const filament = page("api/filament/getSpool");
  const spoolman = page("api/spoolman/getSpool");
  expect(filament.querySelector("article p code")?.textContent).toBe("/api/filament/v1/spools/{code}");
  expect(spoolman.querySelector("article p code")?.textContent).toBe("/spoolman/api/v1/spool/{spool_id}");
  expect(filament.querySelector("tbody td")?.textContent).toBe("code");
  expect(spoolman.querySelector("tbody td")?.textContent).toBe("spool_id");
  expect(filament.querySelector("article a code")?.textContent).toBe("spools:read");
  expect(spoolman.querySelector("article a code")).toBeNull();
});

test("the label operation carries every format, its default and the binary response types", () => {
  const label = page("api/filament/drawSpoolLabel");
  const format = label.querySelector("tbody tr:nth-child(2)");
  expect(format?.querySelector("td:nth-child(3)")?.textContent).toBe("png | svg | pdf");
  expect(format?.querySelector("td:last-child code")?.textContent).toBe("png");
  expect(
    Array.from(label.querySelectorAll("table:last-of-type tbody tr:first-child summary code"), (el) => el.textContent),
  ).toEqual(["image/png", "image/svg+xml", "application/pdf"]);
});

test("a contributor can run and stop the source checkout without navigating to repository files", () => {
  const contribution = page("contribute");
  expect(contribution.querySelector("article a")?.getAttribute("href")).toBe("https://github.com/burdick-dev/prism3d");
  expect(Array.from(contribution.querySelectorAll("pre code"), (el) => el.textContent.split("\n"))).toEqual([
    [
      "git clone https://github.com/burdick-dev/prism3d.git",
      "cd prism3d",
      "docker compose up --build -d --wait",
      "docker compose ps",
    ],
    ["docker compose down"],
  ]);
});
