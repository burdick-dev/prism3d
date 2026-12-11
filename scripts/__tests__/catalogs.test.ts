import { describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { filamentcolors, openprinttag } from "../catalogs";

describe("gathering OpenPrintTag", () => {
  test("each folder's YAML files become one list, in name order, at any depth", () => {
    const data = mkdtempSync(join(tmpdir(), "openprinttag-"));
    try {
      mkdirSync(join(data, "brands"));
      mkdirSync(join(data, "materials", "bambu-lab"), { recursive: true });
      mkdirSync(join(data, "material-packages", "bambu-lab"), { recursive: true });
      writeFileSync(join(data, "brands", "polymaker.yaml"), "slug: polymaker\nname: Polymaker\n");
      writeFileSync(join(data, "brands", "bambu-lab.yaml"), "slug: bambu-lab\nname: Bambu Lab\n");
      writeFileSync(join(data, "brands", "README.md"), "not data");
      writeFileSync(
        join(data, "materials", "bambu-lab", "pla-red.yaml"),
        "slug: pla-red\nname: PLA Red\nprimary_color:\n  color_lab:\n  - 45.1\n  - 58.2\n  - 41.7\n",
      );
      writeFileSync(
        join(data, "material-packages", "bambu-lab", "pla-red-1kg.yaml"),
        "material:\n  slug: pla-red\nnominal_netto_full_weight: 1000\n",
      );

      const gathered = openprinttag(data);

      expect(gathered.brands).toEqual([
        { slug: "bambu-lab", name: "Bambu Lab" },
        { slug: "polymaker", name: "Polymaker" },
      ]);
      expect(gathered.materials).toEqual([
        { slug: "pla-red", name: "PLA Red", primary_color: { color_lab: [45.1, 58.2, 41.7] } },
      ]);
      expect(gathered.packages).toEqual([{ material: { slug: "pla-red" }, nominal_netto_full_weight: 1000 }]);
    } finally {
      rmSync(data, { recursive: true });
    }
  });
});

describe("gathering FilamentColors.xyz", () => {
  test("every page's swatches are kept, in order, until there is no next page", async () => {
    const pages: Record<string, { next: string | null; results: unknown[] }> = {
      first: { next: "second", results: [{ id: 1 }, { id: 2 }] },
      second: { next: null, results: [{ id: 3 }] },
    };
    const gathered = await filamentcolors("first", async (url) => pages[url] ?? { next: null, results: [] });
    expect(gathered).toEqual({ swatches: [{ id: 1 }, { id: 2 }, { id: 3 }] });
  });

  test("pages that lead back to one already read stop the build", async () => {
    const looping = async () => ({ next: "first", results: [] });
    await expect(filamentcolors("first", looping)).rejects.toThrow("the pages loop");
  });
});
