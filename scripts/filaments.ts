// Builds the filament catalogue the service uses for filament details, from the Open Filament
// Database (MIT, https://openfilamentdatabase.org). It keeps only what the details show, and writes
// the dataset's licence beside it, since the MIT licence asks that its notice travel with the data.
//
//   bun scripts/filaments.ts <out-dir> [dataset-url-or-path] [licence-url-or-path]
//
// The image build runs it, so each image carries the data as it was on the day it was built.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { gunzipSync } from "node:zlib";

const dataset = "https://api.openfilamentdatabase.org/json/all.json.gz";
const licence = "https://raw.githubusercontent.com/SimplyPrint/open-filament-database/main/LICENSE";

type Named = { id: string; name: string };
type Source = {
  version: string;
  attribution: { text: string };
  brands: Named[];
  filaments: (Named & {
    brand_id: string;
    material: string;
    density?: number;
    min_print_temperature?: number;
    max_print_temperature?: number;
    min_bed_temperature?: number;
    max_bed_temperature?: number;
    discontinued?: boolean;
    slicer_settings?: { bambustudio?: { id?: string } };
  })[];
  variants: { filament_id: string; name: string; color_hex?: string }[];
};

export type Entry = {
  brand: string;
  name: string;
  material: string;
  /** Bambu's own filament id, such as `GFA00`. */
  bambu: string | null;
  density: number | null;
  nozzle: [number, number] | null;
  bed: [number, number] | null;
  colors: [string, string][];
};

const range = (low?: number, high?: number): [number, number] | null =>
  low != null && high != null && high > 0 ? [low, high] : null;

/** The catalogue: every filament with a Bambu id, which is what a printer can be matched by today. */
export function trim(source: Source) {
  const brands = new Map(source.brands.map((brand) => [brand.id, brand.name]));
  const colors = new Map<string, [string, string][]>();
  for (const variant of source.variants) {
    if (!variant.color_hex || !/^#[0-9a-f]{6}$/i.test(variant.color_hex)) continue;
    const list = colors.get(variant.filament_id) ?? [];
    list.push([variant.name, variant.color_hex.toUpperCase()]);
    colors.set(variant.filament_id, list);
  }
  const filaments: Entry[] = source.filaments
    .filter((filament) => filament.slicer_settings?.bambustudio?.id)
    .map((filament) => ({
      brand: brands.get(filament.brand_id) ?? "",
      name: filament.name,
      material: filament.material,
      bambu: filament.slicer_settings?.bambustudio?.id ?? null,
      density: filament.density ?? null,
      nozzle: range(filament.min_print_temperature, filament.max_print_temperature),
      bed: range(filament.min_bed_temperature, filament.max_bed_temperature),
      colors: colors.get(filament.id) ?? [],
    }));
  return { version: source.version, attribution: source.attribution.text, filaments };
}

async function read(from: string) {
  if (!/^https?:/.test(from)) return readFileSync(from);
  const response = await fetch(from, { headers: { "User-Agent": "prism3d-build" } });
  if (!response.ok) throw new Error(`${from}: ${response.status}`);
  return Buffer.from(await response.arrayBuffer());
}

if (import.meta.main) {
  const [out, from = dataset, notice = licence] = process.argv.slice(2);
  if (!out) throw new Error("usage: bun scripts/filaments.ts <out-dir> [dataset] [licence]");
  const raw = await read(from);
  const text = from.endsWith(".gz") ? gunzipSync(raw).toString("utf8") : raw.toString("utf8");
  const catalogue = trim(JSON.parse(text) as Source);
  mkdirSync(out, { recursive: true });
  writeFileSync(join(out, "filaments.json"), JSON.stringify(catalogue));
  writeFileSync(join(out, "filaments-LICENSE"), await read(notice));
  console.log(`${catalogue.filaments.length} filaments from Open Filament Database ${catalogue.version}`);
}
