import { expect, test } from "bun:test";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { repository } from "../../shared/web/__tests__/help/fixtures.ts";
import { checkLinks } from "../src/links.ts";

test.each([
  "https://github.com/prism3d-app/prism3d/blob/main/README.md",
  "//www.github.com/prism3d-app/prism3d/tree/main/docs",
  "https://github.com:443/PRISM3D-APP/prism3d/%62lob/main/LICENSE",
  "https://raw.githubusercontent.com/prism3d-app/prism3d/main/compose.yaml",
  "//www.github.com/burdick-dev/prism3d/%62lob/main/README.md",
  "https://raw.githubusercontent.com/burdick-dev/prism3d/main/compose.yaml",
])("a site-only page cannot rely on %s", (link) => {
  const root = repository({ "developers/index.html": `<a href='${link}'>File</a>` });
  expect(checkLinks(root)).toEqual([{ page: "/developers/", code: "repository", link }]);
});

test("repository, issues, other projects and examples in code are not file dependencies", () => {
  const root = repository({
    "index.html": `<a href="https://github.com/prism3d-app/prism3d">Source</a>
      <a href="https://github.com/prism3d-app/prism3d/issues/new">Issue</a>
      <a href="https://example.org/">External</a>
      <a href="https://github.com/example/project/blob/main/example.md">Example</a>
      <code>&lt;a href="https://github.com/prism3d-app/prism3d/blob/main/README.md"&gt;</code>`,
  });
  expect(checkLinks(root)).toEqual([]);
});

test("broken site paths, missing fragments, images and unresolved links block publication until fixed", () => {
  const root = repository({
    "docs/index.html": `<a href="/install/">Install</a><a href="https://prism3d.app/#café">Go</a>
      <img src="example.webp"><a data-help="help.offline">Offline</a><a href="https://">Invalid</a>`,
    "index.html": `<h2 id="start">Start</h2>`,
  });
  expect(checkLinks(root)).toEqual([
    { code: "missing-file", page: "/docs/", link: "/install/" },
    { code: "missing-anchor", page: "/docs/", link: "https://prism3d.app/#café" },
    { code: "missing-file", page: "/docs/", link: "example.webp" },
    { code: "invalid-url", page: "/docs/", link: "" },
    { code: "invalid-url", page: "/docs/", link: "https://" },
  ]);
  writeFileSync(join(root, "docs/index.html"), `<a href="../#start">Start</a><img src="example.webp">`);
  writeFileSync(join(root, "docs/example.webp"), new Uint8Array([1, 2]));
  expect(checkLinks(root)).toEqual([]);
});
