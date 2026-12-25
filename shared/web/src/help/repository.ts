import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { readAppManifest } from "../manifest.ts";
import { convertHelpPage } from "./convert.ts";
import type { HelpLink, HelpPage, PageProblem } from "./page.ts";

export type HelpProblem =
  | (PageProblem & { readonly file: string })
  | { readonly code: "duplicate-id"; readonly file: string; readonly id: string }
  | { readonly code: "other-app"; readonly file: string; readonly id: string }
  | { readonly code: "unlisted"; readonly file: string; readonly id: string }
  | { readonly code: "listed-without-page"; readonly file: string; readonly id: string }
  | { readonly code: "missing-image"; readonly file: string; readonly image: string }
  | { readonly code: "missing-page"; readonly file: string; readonly line: number; readonly id: string }
  | { readonly code: "missing-section"; readonly file: string; readonly line: number; readonly id: string };

interface Source {
  readonly app: string;
  readonly path: string;
  readonly file: string;
  readonly page: HelpPage;
}

interface Scan {
  readonly root: string;
  readonly pages: Map<string, Source>;
  readonly listed: Set<string>;
  readonly problems: HelpProblem[];
}

function markdownFiles(folder: string): string[] {
  if (!existsSync(folder)) return [];
  return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const path = join(folder, entry.name);
    if (entry.isDirectory()) return markdownFiles(path);
    return entry.name.endsWith(".md") ? [path] : [];
  });
}

function addPage(scan: Scan, source: Source) {
  const { app, file, page } = source;
  if (!page.id.startsWith(`${app}.`)) scan.problems.push({ code: "other-app", file, id: page.id });
  else if (scan.pages.has(page.id)) scan.problems.push({ code: "duplicate-id", file, id: page.id });
  else scan.pages.set(page.id, source);
}

function checkImages(scan: Scan, { path, file, page }: Source) {
  for (const image of page.images) {
    const found = statSync(join(dirname(path), image), { throwIfNoEntry: false });
    if (!found?.isFile()) scan.problems.push({ code: "missing-image", file, image });
  }
}

function readPage(scan: Scan, app: string, path: string) {
  const file = relative(scan.root, path);
  const result = convertHelpPage(readFileSync(path, "utf8"));
  if (!result.ok) {
    scan.problems.push(...result.problems.map((problem) => ({ ...problem, file })));
    return;
  }
  const source = { app, path, file, page: result.page };
  checkImages(scan, source);
  addPage(scan, source);
}

/** The pages an app's manifest lists. An app without a manifest lists none. */
function listedPages(scan: Scan, app: string) {
  const path = join(scan.root, "apps", app, "web", "manifest.json");
  if (!existsSync(path)) return;
  const manifest = readAppManifest(JSON.parse(readFileSync(path, "utf8")));
  for (const id of manifest.help ?? []) scan.listed.add(id);
}

function checkListing(scan: Scan) {
  for (const [id, { file }] of scan.pages) {
    if (!scan.listed.has(id)) scan.problems.push({ code: "unlisted", file, id });
  }
  for (const id of scan.listed) {
    if (scan.pages.has(id)) continue;
    const app = id.slice(0, id.indexOf("."));
    scan.problems.push({ code: "listed-without-page", file: `apps/${app}/web/manifest.json`, id });
  }
}

function checkLink(scan: Scan, file: string, { id, section, line }: HelpLink) {
  const target = scan.pages.get(id);
  if (!target) scan.problems.push({ code: "missing-page", file, line, id });
  else if (section !== null && !target.page.sections.some(({ anchor }) => anchor === section)) {
    scan.problems.push({ code: "missing-section", file, line, id: `${id}#${section}` });
  }
}

/** Check every app's help pages together, as one repository (ADR 0030). */
export function checkHelp(root: string): HelpProblem[] {
  const scan: Scan = { root, pages: new Map(), listed: new Set(), problems: [] };
  const apps = readdirSync(join(root, "apps"), { withFileTypes: true }).filter((entry) => entry.isDirectory());
  for (const { name } of apps) {
    for (const path of markdownFiles(join(root, "apps", name, "help"))) readPage(scan, name, path);
    listedPages(scan, name);
  }
  checkListing(scan);
  for (const { file, page } of scan.pages.values()) {
    for (const link of page.links) checkLink(scan, file, link);
  }
  return scan.problems;
}
