import { existsSync, lstatSync, readdirSync, readFileSync } from "node:fs";
import { basename, dirname, join, relative } from "node:path";
import { type AppManifest, readAppManifest } from "../manifest.ts";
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
  readonly listed: Map<string, string>;
  readonly problems: HelpProblem[];
}

function newScan(root: string): Scan {
  return { root, pages: new Map(), listed: new Map(), problems: [] };
}

// Only files reached through real directories are eligible, including images.
// A stat on the final image path alone would follow symlinked parent folders.
function helpFiles(folder: string): string[] {
  if (!lstatSync(folder, { throwIfNoEntry: false })?.isDirectory()) return [];
  return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const path = join(folder, entry.name);
    if (entry.isDirectory()) return helpFiles(path);
    return entry.isFile() ? [path] : [];
  });
}

function addPage(scan: Scan, source: Source) {
  const { app, file, page } = source;
  if (!page.id.startsWith(`${app}.`)) scan.problems.push({ code: "other-app", file, id: page.id });
  else if (scan.pages.has(page.id)) scan.problems.push({ code: "duplicate-id", file, id: page.id });
  else scan.pages.set(page.id, source);
}

function checkImages(scan: Scan, { path, file, page }: Source, files: ReadonlySet<string>) {
  for (const image of page.images) {
    if (!files.has(join(dirname(path), image))) scan.problems.push({ code: "missing-image", file, image });
  }
}

function readPage(scan: Scan, app: string, path: string, files: ReadonlySet<string>) {
  const file = relative(scan.root, path);
  const result = convertHelpPage(readFileSync(path, "utf8"));
  if (!result.ok) {
    scan.problems.push(...result.problems.map((problem) => ({ ...problem, file })));
    return;
  }
  const source = { app, path, file, page: result.page };
  checkImages(scan, source, files);
  addPage(scan, source);
}

function scanApp(scan: Scan, folder: string, declaration: AppManifest | null) {
  const files = new Set(helpFiles(join(folder, "help")));
  for (const path of files) {
    if (path.endsWith(".md")) readPage(scan, basename(folder), path, files);
  }
  const manifest = relative(scan.root, join(folder, "web", "manifest.json"));
  for (const id of declaration?.help ?? []) scan.listed.set(id, manifest);
  // Screen entry points belong to the declaring app, so its isolated build can check them too.
  for (const target of Object.values(declaration?.settingsHelp ?? {})) {
    const [id = "", ...fragment] = target.split("#");
    if (!declaration?.help?.includes(id)) scan.problems.push({ code: "missing-page", file: manifest, line: 1, id });
    else checkLink(scan, manifest, { id, section: fragment.length ? fragment.join("#") : null, line: 1 });
  }
}

function checkListing(scan: Scan) {
  const ordered: Source[] = [];
  for (const [id, { file }] of scan.pages) {
    if (!scan.listed.has(id)) scan.problems.push({ code: "unlisted", file, id });
  }
  for (const [id, file] of scan.listed) {
    const source = scan.pages.get(id);
    if (source) ordered.push(source);
    else scan.problems.push({ code: "listed-without-page", file, id });
  }
  return ordered;
}

function checkLink(scan: Scan, file: string, { id, section, line }: HelpLink) {
  const target = scan.pages.get(id);
  if (!target) scan.problems.push({ code: "missing-page", file, line, id });
  else if (section !== null && !target.page.sections.some(({ anchor }) => anchor === section)) {
    scan.problems.push({ code: "missing-section", file, line, id: `${id}#${section}` });
  }
}

function checkLinks(scan: Scan, owner?: string) {
  for (const { file, page } of scan.pages.values()) {
    for (const link of page.links) {
      if (owner === undefined || link.id.startsWith(`${owner}.`)) checkLink(scan, file, link);
    }
  }
}

class HelpError extends Error {
  constructor(readonly problems: readonly HelpProblem[]) {
    super(`Invalid app help: ${JSON.stringify(problems)}`);
  }
}

/** An isolated build can resolve only its own links. Return pages in manifest order. */
export function readAppHelp(folder: string, manifest: AppManifest) {
  const scan = newScan(folder);
  scanApp(scan, folder, manifest);
  const pages = checkListing(scan);
  checkLinks(scan, manifest.id);
  if (scan.problems.length) throw new HelpError(scan.problems);
  return pages;
}

/** Check every app's help pages together, as one repository (ADR 0030). */
export function checkHelp(root: string): HelpProblem[] {
  const scan = newScan(root);
  const apps = readdirSync(join(root, "apps"), { withFileTypes: true }).filter((entry) => entry.isDirectory());
  for (const { name } of apps) {
    const folder = join(root, "apps", name);
    const path = join(folder, "web", "manifest.json");
    const manifest = existsSync(path) ? readAppManifest(JSON.parse(readFileSync(path, "utf8"))) : null;
    scanApp(scan, folder, manifest);
  }
  checkListing(scan);
  checkLinks(scan);
  return scan.problems;
}
