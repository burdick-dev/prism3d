import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { type DefaultTreeAdapterTypes, parseFragment } from "parse5";
import { releases } from "../../host/web/releases.ts";
import { docsPath, sitePath } from "../../shared/web/src/help/addresses.ts";
import { readAppHelp } from "../../shared/web/src/help/repository.ts";
import { readAppManifest } from "../../shared/web/src/manifest.ts";

function* anchors(node: DefaultTreeAdapterTypes.Node): Generator<DefaultTreeAdapterTypes.Element> {
  if ("tagName" in node && node.tagName === "a") yield node;
  if ("childNodes" in node) for (const child of node.childNodes) yield* anchors(child);
}

// Only locate the converter's addressless anchors. Don't re-serialize the
// article: headings, code and escaped examples belong to the converter.
function resolveLinks(html: string) {
  if (!html.includes("<a ")) return html;
  let result = "";
  let offset = 0;
  for (const node of anchors(parseFragment(html, { sourceCodeLocationInfo: true }))) {
    const attr = (name: string) => node.attrs.find((item) => item.name === name)?.value;
    const help = attr("data-help");
    const site = attr("data-site");
    const href = help ? docsPath(help, attr("data-section")) : site ? sitePath(site) : null;
    if (!href) continue;
    const tag = node.sourceCodeLocation?.startTag;
    if (!tag) throw new Error(`Missing link location for ${href}`);
    result += `${html.slice(offset, tag.endOffset - 1)} href="${encodeURI(href).replaceAll("&", "%26")}"`;
    offset = tag.endOffset - 1;
  }
  return result + html.slice(offset);
}

function group(folder: string, app: string) {
  const manifest = readAppManifest(JSON.parse(readFileSync(join(folder, "web/manifest.json"), "utf8")));
  if (manifest.id !== app) throw new Error(`Expected manifest for ${app}, found ${manifest.id}`);
  const pages = readAppHelp(folder, manifest).map(({ page, path }) => ({
    ...page,
    href: docsPath(page.id),
    html: resolveLinks(page.html),
    folder: dirname(path),
  }));
  return { app, label: app === "help" ? "General" : (manifest.sidebar[0]?.label ?? app), pages };
}

export function readDocs(root: string) {
  const apps = join(root, "apps");
  // The full release supplies sidebar order. An app not in that release
  // still publishes on the site, after the installed apps.
  const order = new Set(["help", ...releases.withWorkflow, ...readdirSync(apps).sort()]);
  return Array.from(order)
    .filter((app) => existsSync(join(apps, app, "web/manifest.json")) || existsSync(join(apps, app, "help")))
    .map((app) => group(join(apps, app), app))
    .filter(({ pages }) => pages.length);
}
