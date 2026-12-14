// An invented 3D Filament Profiles export and the preview the service answers for it (#123 step 8).
import { render } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { ImportFilament, Preview } from "../data/import";
import { shelf } from "./spool-fixtures";

export const RACK = "11111111-1111-4111-8111-111111111111";
export const PLA_CABINET = "22222222-2222-4222-8222-222222222222";
export const PETG_CABINET = "33333333-3333-4333-8333-333333333333";
export const DRYER = "44444444-4444-4444-8444-444444444444";

export const FILE = "short_code,brand,material,color\nm1,Acme,PLA,Moss\n";

const rack = { id: RACK, name: "Rack A", kind: "shelf" };

function custom(key: string, brand: string, color: string, spools = 1): ImportFilament {
  return {
    key,
    brand,
    product: "PLA",
    material: "PLA",
    color_name: color,
    maker_color_code: null,
    hexes: [],
    spools,
    source_ids: [`${key}1`],
    match: { kind: "not_in_catalog" },
  };
}

const moss: ImportFilament = {
  ...custom("moss", "Acme", "Moss", 3),
  product: "PLA Matte",
  hexes: ["#556B2F"],
  match: {
    kind: "choose",
    colors: [
      {
        id: "acme-moss",
        filament_id: "acme-matte",
        brand: "Acme",
        filament: "PLA Matte",
        material: "PLA",
        color: "Moss Green",
        hex: "#556B2F",
      },
      {
        id: "acme-olive",
        filament_id: "acme-matte",
        brand: "Acme",
        filament: "PLA Matte",
        material: "PLA",
        color: "Olive",
        hex: "#708238",
      },
    ],
  },
};

export const preview: Preview = {
  file: {
    source: "filament_profiles",
    spools: 14,
    filaments: 9,
    used_up: 2,
    used_up_ids: ["old1", "e11"],
    prices: { priced: 8, without_currency: 3, currency: null },
  },
  filaments: [
    {
      ...custom("red", "Acme", "Red", 2),
      source_ids: ["red1", "R2"],
      match: {
        kind: "matched",
        by: "names",
        color: {
          id: "acme-red",
          filament_id: "acme-basic",
          brand: "Acme",
          filament: "PLA Basic",
          material: "PLA",
          color: "Red",
          hex: "#C00000",
        },
      },
    },
    moss,
    {
      ...custom("dusk", "Fizz", "Dusk", 2),
      product: "PLA Silk",
      match: { kind: "filament_only", filament_id: "fizz-silk" },
    },
    { ...custom("oak", "Woodly", "Oak", 3), product: null },
    custom("e1", "Extra", "One"),
    custom("e2", "Extra", "Two"),
    custom("e3", "Extra", "Three"),
    custom("e4", "Extra", "Four"),
  ],
  differences: [
    {
      filament: "red",
      values: [
        {
          field: "material",
          choices: [
            { value: "PLA", spools: 1, source_ids: ["red1"], preselected: true },
            { value: "PLA+", spools: 1, source_ids: ["R2"], preselected: false },
          ],
        },
      ],
    },
    {
      filament: "oak",
      values: [
        {
          field: "td",
          choices: [
            { value: 3.2, spools: 2, source_ids: ["oak1", "oak2"], preselected: true },
            { value: 32, spools: 1, source_ids: ["OAK3"], preselected: false },
          ],
        },
        {
          field: "hex",
          choices: [
            { value: "#9C7A4F", spools: 2, source_ids: ["oak1", "oak2"], preselected: true },
            { value: "#A0805A", spools: 1, source_ids: ["OAK3"], preselected: false },
          ],
        },
      ],
    },
  ],
  refills: [
    { empty_grams: 240, refills: 3, source_ids: ["a", "b", "c"], reusable_spools: [] },
    {
      empty_grams: 165,
      refills: 1,
      source_ids: ["d"],
      reusable_spools: [{ id: "type-sunlu", name: "Sunlu reusable spool", empty_grams: 165 }],
    },
    { empty_grams: null, refills: 1, source_ids: ["e"], reusable_spools: [] },
  ],
  places: {
    locations: [
      { text: "rack a", spools: 3, kind: "yours", place: rack },
      {
        text: "Cabinet",
        spools: 2,
        kind: "close",
        places: [
          { id: PLA_CABINET, name: "PLA cabinet", kind: "cabinet" },
          { id: PETG_CABINET, name: "PETG cabinet", kind: "cabinet" },
        ],
      },
      { text: "Garage", spools: 2, kind: "new" },
      { text: "Attic", spools: 1, kind: "new" },
      { text: "Printer: H3C", spools: 1, kind: "on_printer" },
    ],
    printer_destination: rack,
    not_placed: 2,
  },
  already_here: [
    { source_id: "old1", code: "C3MWP", reason: "imported" },
    { source_id: "old2", code: "D4GKR", reason: "imported" },
  ],
  likely_duplicates: [
    { source_id: "red1", yours: [{ code: "N5RKA", grams: 1000 }] },
    {
      source_id: "R2",
      yours: [
        { code: "N5RKA", grams: 1000 },
        { code: "Q5DMX", grams: 1000 },
      ],
    },
  ],
  summary: {
    matched_filaments: 1,
    matched_spools: 2,
    to_match_filaments: 7,
    to_match_spools: 10,
    places_to_check: 1,
    places_to_create: 2,
    already_here: 2,
  },
};

/** Your places as the Places page reads them; the import needs only names and kinds. */
const places = {
  places: [
    { ...rack, spools: [] },
    { id: PLA_CABINET, name: "PLA cabinet", kind: "cabinet", spools: [] },
    { id: PETG_CABINET, name: "PETG cabinet", kind: "cabinet", spools: [] },
    { id: DRYER, name: "Dryer", kind: "dryer", spools: [] },
    { id: "55555555-5555-4555-8555-555555555555", name: "H3C AMS 1", kind: "ams", spools: [] },
  ],
  not_placed: [],
};

export const PREVIEW = "POST /api/filament/import/preview";
export const IMPORT = "POST /api/filament/import";

/** Opens the app at `path` with the import's API faked; `routes` replace the defaults. */
export function openImport(path = "/filament/import", routes: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", path);
  const api = fakeApi({
    [PREVIEW]: { body: preview },
    [IMPORT]: {
      status: 201,
      body: { spools: 12, codes: ["F4JTZ"], places_created: 2, reusable_spools_created: 1, skipped: 2 },
    },
    "GET /api/filament/places": { body: places },
    "GET /api/filament/spools": { body: shelf },
    ...routes,
  });
  render(<FilamentApp />);
  return api;
}
