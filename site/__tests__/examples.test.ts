import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import "../../shared/web/__tests__/setup.ts";

for (const { guide, path } of [
  { guide: "guides", path: "/api/filament/v1/token" },
  { guide: "guides/inventory", path: "/api/filament/v1/spools?limit=1" },
]) {
  test(`${guide} keeps server examples out of search and credentials out of URLs`, () => {
    const template = document.createElement("template");
    template.innerHTML = readFileSync(join(import.meta.dirname, "../dist/developers", guide, "index.html"), "utf8");
    const codes = template.content.querySelectorAll("article details[data-pagefind-ignore] pre code");
    const urls = Array.from(codes, (code) => code.textContent.split(/["']/).filter((part) => URL.parse(part)?.host));
    const url = `https://workshop.example${path}`;
    expect(urls).toEqual([[url], [url], [url]]);
  });
}
