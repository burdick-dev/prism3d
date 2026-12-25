import { readdirSync, readFileSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { type DefaultTreeAdapterTypes, parse } from "parse5";
import { linkTarget } from "../../shared/web/src/help/links.ts";

interface Page {
  readonly ids: Set<string>;
  readonly links: string[];
}

export interface Problem {
  readonly code: "repository" | "missing-file" | "missing-anchor" | "invalid-url";
  readonly page: string;
  readonly link: string;
}

function collect(node: DefaultTreeAdapterTypes.Node, page: Page) {
  if ("childNodes" in node) for (const child of node.childNodes) collect(child, page);
  if (!("attrs" in node)) return;
  for (const { name, value } of node.attrs) {
    if (name === "id") page.ids.add(value);
    if (name === "href" || name === "src") page.links.push(value);
  }
  if (node.tagName === "a" && !node.attrs.some(({ name }) => name === "href")) page.links.push("");
}

// Resolve as a browser would, including protocol-relative URLs and entity
// escapes. Never make network requests to verify someone else's site.
function targetProblem(files: ReadonlyMap<string, Page>, page: string, link: string): Problem["code"] | null {
  if (!link.trim()) return "invalid-url";
  const url = new URL(link, `https://prism3d.app${page}`);
  if (url.protocol !== "http:" && url.protocol !== "https:") return "invalid-url";
  const host = url.hostname.replace(/\.$/, "");
  const path = decodeURIComponent(url.pathname);
  const canonical = `https://${host}${path.replace(/\/+/g, "/")}`;
  if (linkTarget(canonical, 0).kind === "repository") return "repository";
  if (host !== "prism3d.app") return null;
  const target = files.get(path) ?? files.get(`${path.replace(/\/$/, "")}/index.html`);
  if (!target) return "missing-file";
  if (url.hash && !target.ids.has(decodeURIComponent(url.hash.slice(1)))) return "missing-anchor";
  return null;
}

function readSite(directory: string) {
  const files = new Map<string, Page>();
  for (const file of readdirSync(directory, { recursive: true, withFileTypes: true })) {
    if (!file.isFile()) continue;
    const path = join(file.parentPath, file.name);
    const page: Page = { ids: new Set(), links: [] };
    if (file.name.endsWith(".html")) collect(parse(readFileSync(path, "utf8")), page);
    files.set(`/${relative(directory, path).split(sep).join("/")}`, page);
  }
  return files;
}

export function checkLinks(directory: string): Problem[] {
  const files = readSite(directory);
  const problems: Problem[] = [];
  for (const [file, { links }] of files) {
    const page = file.replace(/\/index\.html$/, "/");
    for (const link of links) {
      try {
        const code = targetProblem(files, page, link);
        if (code) problems.push({ code, page, link });
      } catch (error) {
        if (!(error instanceof URIError || error instanceof TypeError)) throw error;
        problems.push({ code: "invalid-url", page, link });
      }
    }
  }
  return problems;
}
