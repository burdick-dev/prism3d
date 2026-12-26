import { expect, test } from "bun:test";
import { convertHelpPage } from "../../src/help/convert.ts";

const front = "---\nid: filament.places\ntitle: Places and holders\n---\n";

function converted(body: string) {
  const result = convertHelpPage(front + body);
  if (!result.ok) throw new Error(`Rejected: ${JSON.stringify(result.problems)}`);
  return { ...result.page, dom: new DOMParser().parseFromString(result.page.html, "text/html").body };
}

function problems(source: string) {
  const result = convertHelpPage(source);
  return result.ok ? [] : result.problems;
}

const only = (body: string) => problems(front + body);

test("a page's identity comes from its front matter and its sections from its headings", () => {
  const page = converted("\n## Where spools live\n\nA place is a shelf.\n\n### Dry boxes\n");
  expect([page.id, page.title]).toEqual(["filament.places", "Places and holders"]);
  expect(page.sections).toEqual([
    { depth: 2, anchor: "where-spools-live", title: "Where spools live" },
    { depth: 3, anchor: "dry-boxes", title: "Dry boxes" },
  ]);
  expect(page.dom.querySelector("#dry-boxes")?.tagName).toBe("H3");
});

test("text styles, lists, tables and code keep their structure", () => {
  const page = converted(
    "**Bold**, *emphasis* and `code`.\n\n1. one\n2. two\n\n- three\n\n| Kind | Example |\n| --- | --- |\n| Shelf | Rack A |\n\n```sh\necho hello\n```\n",
  );
  expect([...page.dom.children].map((element) => element.tagName)).toEqual(["P", "OL", "UL", "TABLE", "PRE"]);
  expect(page.dom.querySelectorAll("strong, em, p code")).toHaveLength(3);
  expect(page.dom.querySelector("pre code")?.getAttribute("class")).toBe("language-sh");
  expect(page.text).toBe("Bold, emphasis and code. one two three Kind Example Shelf Rack A echo hello");
});

test("note and warning callouts become labelled asides without their marker", () => {
  const page = converted("> [!NOTE]\n> Moving a spool records it.\n\n> [!WARNING]\n>\n> This cannot be undone.\n");
  const asides = [...page.dom.querySelectorAll("aside")];
  expect(asides.map((aside) => aside.getAttribute("data-callout"))).toEqual(["note", "warning"]);
  expect(asides.map((aside) => aside.querySelectorAll("p").length)).toEqual([2, 2]);
  expect(page.text).toBe("Moving a spool records it. This cannot be undone.");
});

test("an image alone on its line becomes a figure with its caption under it", () => {
  const page = converted('![The label preview](images/label.png "The code is on the right.")\n');
  const figure = page.dom.querySelector("figure");
  expect([...(figure?.children ?? [])].map((child) => child.tagName)).toEqual(["IMG", "FIGCAPTION"]);
  expect(figure?.querySelector("img")?.getAttribute("src")).toBe("images/label.png");
  expect(page.images).toEqual(["images/label.png"]);
});

test("help and site links carry their target and no address, so the reader decides where they go", () => {
  const page = converted(
    "[Connect](help:printers.connect) [Low stock](help:filament.settings#low-stock) [Film](site:tutorials/first-print) [Spoolman](https://github.com/Donkie/Spoolman)\n",
  );
  const links = [...page.dom.querySelectorAll("a")].map((link) => ({
    href: link.getAttribute("href"),
    help: link.getAttribute("data-help"),
    section: link.getAttribute("data-section"),
    site: link.getAttribute("data-site"),
    external: link.hasAttribute("data-external"),
  }));
  expect(links).toEqual([
    { href: null, help: "printers.connect", section: null, site: null, external: false },
    { href: null, help: "filament.settings", section: "low-stock", site: null, external: false },
    { href: null, help: null, section: null, site: "tutorials/first-print", external: false },
    { href: "https://github.com/Donkie/Spoolman", help: null, section: null, site: null, external: true },
  ]);
  expect(page.links).toEqual([
    { id: "printers.connect", section: null, line: 5 },
    { id: "filament.settings", section: "low-stock", line: 5 },
  ]);
});

test.each([
  ["raw HTML", '<span onclick="x()">hi</span>\n', { code: "not-allowed", node: "html" }],
  ["a horizontal rule", "one\n\n***\n", { code: "not-allowed", node: "thematicBreak" }],
  ["struck text", "~~old~~\n", { code: "not-allowed", node: "delete" }],
  ["a footnote", "text[^1]\n\n[^1]: note\n", { code: "not-allowed", node: "footnoteReference" }],
  ["a reference link", "[a][b]\n\n[b]: https://example.com\n", { code: "not-allowed", node: "linkReference" }],
  ["a task list", "- [ ] todo\n", { code: "not-allowed", node: "taskListItem" }],
  ["a second title", "# Title\n", { code: "heading-depth", depth: 1 }],
  ["a fourth heading level", "#### Deep\n", { code: "heading-depth", depth: 4 }],
  ["a heading with no words", "## !!!\n", { code: "heading-text" }],
  ["a heading inside a list", "- ## Inside\n", { code: "heading-depth", depth: 2 }],
  ["code without a language", "```\nx\n```\n", { code: "code-language" }],
  ["a plain quote", "> quoted\n", { code: "callout" }],
  ["another callout kind", "> [!TIP]\n> x\n", { code: "callout" }],
  ["a list inside a list", "- one\n  - two\n", { code: "nested-list" }],
  ["a relative link", "[x](../other.md)\n", { code: "link", url: "../other.md" }],
  ["a help link to no ID", "[x](help:printers)\n", { code: "link", url: "help:printers" }],
  ["an image from another folder", '![a](../x.png "c")\n', { code: "image-path", url: "../x.png" }],
  ["a remote image", '![a](https://example.com/x.png "c")\n', { code: "image-path" }],
  ["an image with no caption", "![a](x.png)\n", { code: "image-text" }],
  ["an image with no alternative text", '![](x.png "c")\n', { code: "image-text" }],
  ["an image within a sentence", 'see ![a](x.png "c")\n', { code: "image-inline" }],
])("%s is rejected", (_name, body, problem) => {
  expect(only(body)).toContainEqual(expect.objectContaining(problem));
});

for (const owner of ["prism3d-app", "burdick-dev"]) {
  test.each([
    `https://github.com/${owner}/prism3d/blob/main/deploy/alpha/README.md`,
    `https://github.com/${owner}/prism3d/tree/main/docs`,
    `http://www.github.com/${owner}/prism3d/raw/main/LICENSE`,
    `https://raw.githubusercontent.com/${owner}/prism3d/main/compose.yaml`,
    `HTTPS://github.com:443/${owner.toUpperCase()}/prism3d/blob/main/README.md`,
  ])("a link to a file in this repository is rejected: %s", (url) => {
    expect(only(`[x](${url})\n`)).toEqual([{ code: "repository-link", url, line: 5 }]);
  });

  test(`the ${owner} repository and its issues can be linked`, () => {
    const root = `https://github.com/${owner}/prism3d`;
    expect(only(`[a](${root}) [b](${root}/issues/new)\n`)).toEqual([]);
  });
}

test("a word split by styling or a line break reads as written in search", () => {
  expect(converted("print**er**  \nnext\nline\n").text).toBe("printer next line");
});

test("an address's scheme is read in any case", () => {
  expect(only("[a](HTTPS://example.com)\n")).toEqual([]);
});

test("two headings that would share an anchor are rejected", () => {
  expect(only("## Set up\n\n## Set up!\n")).toEqual([{ code: "duplicate-section", anchor: "set-up", line: 7 }]);
});

test.each([
  ["no front matter", "Body\n"],
  ["no title", "---\nid: filament.places\n---\n"],
  ["an ID without its app", "---\nid: places\ntitle: Places\n---\n"],
  ["an extra field", "---\nid: filament.places\ntitle: Places\nroles: admin\n---\n"],
  ["unreadable YAML", "---\nid: [\n---\n"],
])("a page with %s is rejected", (_name, source) => {
  expect(problems(source)).toEqual([{ code: "front-matter", line: 1 }]);
});
