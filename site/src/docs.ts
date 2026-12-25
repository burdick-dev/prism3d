import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { releases } from "../../host/web/releases.ts";
import { docsPath, sitePath } from "../../shared/web/src/help/addresses.ts";
import { readAppHelp } from "../../shared/web/src/help/repository.ts";
import { readAppManifest } from "../../shared/web/src/manifest.ts";

// These are the converter's addressless anchors, not author HTML. Keep the
// rest of the fragment (including escaped code samples) byte-for-byte.
export function resolveLinks(html: string) {
  return html.replace(/<a [^>]*>/g, (tag) => {
    const help = / data-help="([^"]+)"/.exec(tag)?.[1];
    const site = / data-site="([^"]+)"/.exec(tag)?.[1];
    const section = / data-section="([^"]+)"/.exec(tag)?.[1];
    const href = help ? docsPath(help, section) : site ? sitePath(site) : null;
    if (!href) return tag;
    return `<a href="${href}"${tag.slice(2)}`;
  });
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
