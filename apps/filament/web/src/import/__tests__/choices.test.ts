import { expect, test } from "bun:test";
import { swatchFill } from "../../data/format";
import { draftOf, filamentName, importBody, type Preview, put, swatchOf } from "../../data/import";
import { refillOf, typeLabels } from "../../data/import-refills";
import { importing, tiles } from "../../data/import-tally";
import { moss, noChoices, preview, red } from "./sample";

test("unmapped locations go to Holding rather than creating shelves or using the suggested printer destination", () => {
  expect(importBody("filament_profiles", "", preview, draftOf(preview))).toMatchObject({
    places: { Cabinet: { not_placed: true }, Garage: { not_placed: true }, Attic: { not_placed: true } },
    on_printer: { not_placed: true },
  });
});

test("exact places and prices with currencies need no choices", () => {
  const plain: Preview = {
    ...noChoices,
    file: { ...noChoices.file, prices: { priced: 2, without_currency: 0, currency: "GBP" } },
  };
  const draft = draftOf(plain);
  expect(draft.currency).toBe("GBP");
  expect(importBody("spoolman", "[]", plain, draft)).toEqual({
    source: "spoolman",
    file: "[]",
    used_up: true,
    filaments: {},
    differences: {},
    refills: [],
    places: {},
  });
});

test("a location named __proto__ can be kept in Holding or mapped like any other location", () => {
  const places: Preview["places"] = {
    locations: [{ text: "__proto__", spools: 1, kind: "new" }],
    printer_destination: null,
    not_placed: 0,
  };
  const sample = { ...noChoices, places };
  const draft = draftOf(sample);
  expect(JSON.stringify(importBody("spoolman", "[]", sample, draft).places)).toBe('{"__proto__":{"not_placed":true}}');
  const changed = { ...draft, places: put(draft.places, "__proto__", { create: true }) };
  expect(JSON.stringify(importBody("spoolman", "[]", sample, changed).places)).toBe('{"__proto__":{"create":true}}');
});

test("a refill weight left unnamed is left to the import, and a new name is trimmed", () => {
  const draft = { ...draftOf(preview), refills: { "240": { name: "  " }, "165": { name: " Mine " } } };
  expect(importBody("filament_profiles", "", preview, draft).refills).toEqual([{ empty_grams: 165, name: "Mine" }]);
});

test("used-up spools, existing spools and skipped duplicates reduce the import by each spool at most once", () => {
  const file = { ...preview.file, used_up_ids: ["old1", "R2"] };
  expect(importing(preview, { usedUp: true, skip: [], filaments: {} })).toBe(12);
  expect(importing(preview, { usedUp: false, skip: [], filaments: {} })).toBe(11);
  expect(importing(preview, { usedUp: true, skip: ["R2"], filaments: {} })).toBe(11);
  expect(importing({ ...preview, file }, { usedUp: false, skip: ["R2"], filaments: {} })).toBe(11);
});

test("spools of a skipped filament are left out once, including any skipped as duplicates", () => {
  expect(importing(preview, { usedUp: true, skip: [], filaments: { red: "skip" } })).toBe(10);
  expect(importing(preview, { usedUp: true, skip: ["red1"], filaments: { red: "skip" } })).toBe(10);
});

test("only explicitly unticked likely duplicates are sent as skips", () => {
  const draft = draftOf(preview);
  expect(importBody("filament_profiles", "", preview, draft)).not.toHaveProperty("skip");
  expect(importBody("filament_profiles", "", preview, { ...draft, skip: ["R2"] }).skip).toEqual(["R2"]);
});

test("the last step counts catalog matches and shelf creation after choices", () => {
  const draft = {
    ...draftOf(preview),
    filaments: { moss: "acme-olive" },
    places: { Garage: { create: true } },
  } satisfies ReturnType<typeof draftOf>;
  expect(tiles(preview, draft).map((tile) => tile.count)).toEqual([2, 6, 4, 2]);
});

test("a filament's swatch shows its one color or each of its colors", () => {
  const fill = (hexes: string[]) => {
    const swatch = swatchOf({ ...moss, hexes });
    return swatchFill(swatch.hex, swatch.hexes);
  };
  expect(fill(["#556B2F"])).toBe("#556B2F");
  expect(fill(["#556B2F", "#708238"])).toBe("conic-gradient(#556B2F, #708238)");
  expect(fill([])).toBeUndefined();
});

test("a filament reads by brand, product or material, and color", () => {
  expect(filamentName({ ...red, product: null })).toBe("Acme PLA · Red");
  expect(filamentName({ ...red, brand: null, product: null, material: null, color_name: null })).toBe("");
});

test("reusable types of one name read apart near a type already named like a numbered one", () => {
  const type = (id: string, name: string) => ({ id, name, empty_grams: 165 });
  const types = [type("a", "X"), type("b", "X"), type("c", "X (2)")];
  expect(typeLabels(types).map((each) => each.label)).toEqual(["X", "X (3)", "X (2)"]);
  expect(refillOf("X (2)", types)).toEqual({ id: "c" });
  expect(refillOf("X (3)", types)).toEqual({ id: "b" });
});
