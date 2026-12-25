import type { Root } from "mdast";
import rehypeStringify from "rehype-stringify";
import remarkFrontmatter from "remark-frontmatter";
import remarkGfm from "remark-gfm";
import remarkParse from "remark-parse";
import remarkRehype from "remark-rehype";
import { unified } from "unified";
import { parse } from "yaml";
import { type Conversion, helpId } from "./page.ts";
import { type Findings, walk } from "./rules.ts";

const reader = unified().use(remarkParse).use(remarkFrontmatter).use(remarkGfm);
const writer = unified().use(remarkRehype).use(rehypeStringify);

interface FrontMatter {
  readonly id: string;
  readonly title: string;
}

function yamlValue(source: string): unknown {
  try {
    return parse(source);
  } catch {
    // Unreadable YAML is reported like any other bad front matter.
    return null;
  }
}

const isText = (value: unknown): value is string => typeof value === "string" && value.trim().length > 0;

/** An ID and a title, and nothing else. */
function isFrontMatter(value: unknown): value is FrontMatter {
  if (typeof value !== "object" || value === null || Object.keys(value).length !== 2) return false;
  const { id, title }: { readonly id?: unknown; readonly title?: unknown } = value;
  return isHelpId(id) && isText(title);
}

function isHelpId(value: unknown) {
  return isText(value) && helpId.test(value);
}

function frontMatter(tree: Root): FrontMatter | null {
  const [first] = tree.children;
  if (first?.type !== "yaml") return null;
  const value = yamlValue(first.value);
  return isFrontMatter(value) ? value : null;
}

/** Read one help page, rejecting what the app and the site can't both draw, and write its HTML. */
export function convertHelpPage(source: string): Conversion {
  const tree = reader.parse(source);
  const meta = frontMatter(tree);
  if (!meta) return { ok: false, problems: [{ code: "front-matter", line: 1 }] };
  const body: Root = { type: "root", children: tree.children.slice(1) };
  const found: Findings = { problems: [], sections: [], links: [], images: [], text: [] };
  walk(body, { parent: body, inList: false, found });
  if (found.problems.length) return { ok: false, problems: found.problems };
  const html = writer.stringify(writer.runSync(body));
  const { sections, links, images } = found;
  const text = found.text.join(" ").replace(/\s+/g, " ").trim();
  return { ok: true, page: { id: meta.id, title: meta.title, html, sections, text, links, images } };
}
