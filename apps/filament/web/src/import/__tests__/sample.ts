import type { ImportFilament, Preview } from "../../data/import";

export const rackCode = "RKA";
export const plaCabinet = "PC2";
export const petgCabinet = "PC3";
export const dryer = "DR4";
export const fileText = "short_code,brand,material,color\nm1,Acme,PLA,Moss\n";

const rack = { code: rackCode, name: "Rack A", kind: "shelf" };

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

export const red: ImportFilament = {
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
};

export const moss: ImportFilament = {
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

/** An invented 3D Filament Profiles export with all four steps exercised. */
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
    red,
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
          { code: plaCabinet, name: "PLA cabinet", kind: "cabinet" },
          { code: petgCabinet, name: "PETG cabinet", kind: "cabinet" },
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

export const places = {
  places: [
    { ...rack, spools: [] },
    { code: plaCabinet, name: "PLA cabinet", kind: "cabinet", spools: [] },
    { code: petgCabinet, name: "PETG cabinet", kind: "cabinet", spools: [] },
    { code: dryer, name: "Dryer", kind: "dryer", spools: [] },
    { code: "AM5", name: "H3C AMS 1", kind: "ams", spools: [] },
  ],
  not_placed: [],
};

export const noChoices: Preview = {
  ...preview,
  file: {
    source: "filament_profiles",
    spools: 2,
    filaments: 1,
    used_up: 0,
    used_up_ids: [],
    prices: { priced: 0, without_currency: 0, currency: null },
  },
  filaments: [red],
  differences: [],
  refills: [],
  places: {
    locations: [{ text: "rack a", spools: 1, kind: "yours", place: rack }],
    printer_destination: null,
    not_placed: 0,
  },
  already_here: [{ source_id: "t1", code: "G7QXA", reason: "tag" }],
  likely_duplicates: [],
  summary: {
    ...preview.summary,
    to_match_filaments: 0,
    to_match_spools: 0,
    places_to_check: 0,
    places_to_create: 0,
    already_here: 1,
  },
};
