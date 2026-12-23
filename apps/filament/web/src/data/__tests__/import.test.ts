import { describe, expect, test } from "bun:test";
import { firstItems, nth } from "../../../../../../shared/web/__tests__/items";
import { preview } from "../../import/__tests__/sample";
import { swatchFill } from "../format";
import { draftOf, filamentName, importBody, type Preview, put, swatchOf } from "../import";
import { importing } from "../import-tally";

/** A file with every price in a currency, no refills and nothing on a printer. */
const plain: Preview = {
  ...preview,
  file: { ...preview.file, prices: { priced: 2, without_currency: 0, currency: "GBP" } },
  refills: [],
  places: { locations: [{ text: "Loft", spools: 1, kind: "new" }], printer_destination: null, not_placed: 0 },
};

describe("what Import sends", () => {
  test("unmapped locations go to Holding instead of creating shelves or using a suggested printer destination", () => {
    expect(importBody("filament_profiles", "", preview, draftOf(preview))).toMatchObject({
      places: { Cabinet: { not_placed: true }, Garage: { not_placed: true }, Attic: { not_placed: true } },
      on_printer: { not_placed: true },
    });
    const draft = draftOf(plain);
    expect(draft.currency).toBe("GBP");
    expect(importBody("spoolman", "[]", plain, draft)).toEqual({
      source: "spoolman",
      file: "[]",
      used_up: true,
      filaments: {},
      differences: {},
      refills: [],
      places: { Loft: { not_placed: true } },
    });
  });

  test("a location named __proto__ is a place like any other", () => {
    const places: Preview["places"] = {
      locations: [{ text: "__proto__", spools: 1, kind: "new" }],
      printer_destination: null,
      not_placed: 0,
    };
    const draft = draftOf({ ...plain, places });
    const sent = (chosen: typeof draft) => JSON.stringify(importBody("spoolman", "[]", plain, chosen).places);
    expect(sent(draft)).toBe('{"__proto__":{"not_placed":true}}');
    const chosen = { ...draft, places: put(draft.places, "__proto__", { create: true }) };
    expect(sent(chosen)).toBe('{"__proto__":{"create":true}}');
    const proto = "__proto__";
    expect(chosen.places[proto]).toEqual({ create: true });
  });

  test("a refill weight left unnamed is left to the import, and spaces are trimmed", () => {
    const draft = { ...draftOf(preview), refills: { "240": { name: "  " }, "165": { name: " Mine " } } };
    expect(importBody("filament_profiles", "", preview, draft).refills).toEqual([{ empty_grams: 165, name: "Mine" }]);
  });

  test("spools imported leave out those already here and, when unticked, the used-up ones and duplicates", () => {
    expect(importing(preview, { usedUp: true, skip: [], filaments: {} })).toBe(12);
    expect(importing(preview, { usedUp: false, skip: [], filaments: {} })).toBe(11);
    expect(importing(preview, { usedUp: true, skip: ["R2"], filaments: {} })).toBe(11);
  });

  test("spools of a filament chosen not to import are left out, once, with the ones left out otherwise", () => {
    const [first] = firstItems(preview.filaments, 1);
    const draft = { usedUp: true, skip: [], filaments: { [first.key]: "skip" } };
    expect(importing(preview, draft)).toBe(12 - first.source_ids.length);
    const both = { ...draft, skip: [nth(first.source_ids, 0)] };
    expect(importing(preview, both)).toBe(12 - first.source_ids.length);
  });

  test("a used-up spool already here or unticked is left out once", () => {
    const file = { ...preview.file, used_up_ids: ["old1", "R2"] };
    expect(importing({ ...preview, file }, { usedUp: false, skip: ["R2"], filaments: {} })).toBe(11);
  });

  test("an unticked likely duplicate is skipped; none unticked sends no skip", () => {
    const draft = draftOf(preview);
    expect(importBody("filament_profiles", "", preview, draft)).not.toHaveProperty("skip");
    expect(importBody("filament_profiles", "", preview, { ...draft, skip: ["R2"], filaments: {} }).skip).toEqual([
      "R2",
    ]);
  });

  test("a filament's swatch shows its one color, or each of its colors", () => {
    const [, moss] = firstItems(preview.filaments, 2);
    const fill = (hexes: string[]) => {
      const swatch = swatchOf({ ...moss, hexes });
      return swatchFill(swatch.hex, swatch.hexes);
    };
    expect(fill(["#556B2F"])).toBe("#556B2F");
    expect(fill(["#556B2F", "#708238"])).toBe("conic-gradient(#556B2F, #708238)");
    expect(fill([])).toBeUndefined();
  });

  test("a filament reads by brand, product or material, and color", () => {
    const [red] = firstItems(preview.filaments, 1);
    expect(filamentName({ ...red, product: null })).toBe("Acme PLA · Red");
    expect(filamentName({ ...red, brand: null, product: null, material: null, color_name: null })).toBe("");
  });
});
