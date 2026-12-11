// Gathers the catalogs the filament service merges into the Open Filament Database (ADR 0016) into
// one JSON file each. It changes nothing in them: the service reads and merges them.
//
//   bun scripts/catalogs.ts openprinttag <repository-data-dir> <out.json>
//     Every YAML file under data/brands, data/materials and data/material-packages of the
//     OpenPrintTag database (MIT, https://openprinttag.org), as {brands, materials, packages}.
//   bun scripts/catalogs.ts filamentcolors <out.json> [api-url]
//     Every swatch from the FilamentColors.xyz API (CC BY 4.0, https://filamentcolors.xyz), as
//     {swatches}, a page at a time.
//
// The image build runs it, so each image carries the data as it was on the day it was built.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const swatchesUrl = "https://filamentcolors.xyz/api/swatch/?page_size=100";

/** The folders gathered, and the list each becomes. */
const folders = { brands: "brands", materials: "materials", packages: "material-packages" } as const;

type Gathered = Record<keyof typeof folders, unknown[]>;

/** Every `.yaml` file under `dir`, at any depth, in name order so a build is repeatable. */
function yamlFiles(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true })
    .sort((a, b) => a.name.localeCompare(b.name))
    .flatMap((entry) => {
      const path = join(dir, entry.name);
      if (entry.isDirectory()) return yamlFiles(path);
      return entry.name.endsWith(".yaml") ? [path] : [];
    });
}

/** The OpenPrintTag database under `data`, each folder's files parsed into one list. */
export function openprinttag(data: string): Gathered {
  const gathered = { brands: [], materials: [], packages: [] } as Gathered;
  for (const [list, folder] of Object.entries(folders) as [keyof Gathered, string][]) {
    for (const file of yamlFiles(join(data, folder))) {
      gathered[list].push(Bun.YAML.parse(readFileSync(file, "utf8")));
    }
  }
  return gathered;
}

type Page = { next: string | null; results: unknown[] };

/**
 * Every swatch, following the API's pages from `first`. A page that fails, or a next page on any
 * site but `first`'s, stops the build: the answers choose the next address, and the build asks
 * only the swatch API.
 */
export async function filamentcolors(
  first: string,
  get: (url: string) => Promise<Page> = fetchPage,
): Promise<{ swatches: unknown[] }> {
  const origin = new URL(first).origin;
  const swatches: unknown[] = [];
  const seen = new Set<string>();
  for (let url: string | null = first; url; ) {
    if (new URL(url).origin !== origin) throw new Error(`${url} is not on ${origin}; the build reads only it`);
    if (seen.has(url)) throw new Error(`${url} was already read; the pages loop`);
    seen.add(url);
    const page: Page = await get(url);
    swatches.push(...page.results);
    url = page.next;
  }
  return { swatches };
}

async function fetchPage(url: string): Promise<Page> {
  // A redirect could lead anywhere, so one stops the build instead.
  const response = await fetch(url, { headers: { "User-Agent": "prism3d-image-build" }, redirect: "error" });
  if (!response.ok) throw new Error(`${url} answered ${response.status}`);
  return (await response.json()) as Page;
}

if (import.meta.main) {
  const [command, ...args] = process.argv.slice(2);
  if (command === "openprinttag" && args.length === 2) {
    const [data, out] = args as [string, string];
    writeFileSync(out, JSON.stringify(openprinttag(data)));
  } else if (command === "filamentcolors" && args.length >= 1) {
    const [out, url = swatchesUrl] = args as [string, string?];
    writeFileSync(out, JSON.stringify(await filamentcolors(url)));
  } else {
    console.error("usage: catalogs.ts openprinttag <data-dir> <out.json> | filamentcolors <out.json> [api-url]");
    process.exit(2);
  }
}
