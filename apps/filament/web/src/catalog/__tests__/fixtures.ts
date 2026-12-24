import type { Card, Color, ColorPage, FilamentPage, Measurement, Overview, Page } from "../../data/catalog";

export const attribution =
  "Filament data from the Open Filament Database (https://openfilamentdatabase.org). Missing or wrong filament? Add it at https://openfilamentdatabase.org";

const materials = ["PLA", "PETG", "PCTG", "ABS", "ASA", "TPU", "PA", "PC"];
export const overview: Overview = {
  version: "2026-12-01",
  attribution,
  filament_count: 2285,
  brand_count: 186,
  materials: materials.map((name, index) => ({ id: name, name, count: 900 - index * 100 })),
  brands: [
    { id: "bambu_lab", name: "Bambu Lab", count: 120 },
    { id: "jayo", name: "JAYO", count: 90 },
    { id: "panchroma", name: "Panchroma", count: 80 },
    { id: "prusament", name: "Prusament", count: 70 },
    { id: "polymaker", name: "Polymaker", count: 60 },
  ],
  colors: ["red", "orange", "yellow", "green", "blue", "purple", "black", "white", "gray"],
};

export function card(id: string, name: string, extra: Partial<Card> = {}): Card {
  return {
    id,
    brand: "Polymaker",
    name,
    material: "PLA",
    diameters: [1.75],
    color_count: 28,
    swatches: ["#ff0000", "#00ff00", "#0000ff", "#ffffff", "#000000", "#888888", "#ffcc00", "#cc00ff"],
    nozzle: { min: 190, max: 230 },
    bed: { min: 25, max: 60 },
    drying: { temperature: 55, hours: 6 },
    discontinued: false,
    owned: 0,
    ...extra,
  };
}

export function page(filaments: Card[], total = filaments.length, offset = 0): Page {
  return { attribution, total, offset, filaments };
}

export function result(
  property: string,
  direction: string | null,
  value: number,
  unit: string,
  extra: Partial<Measurement> = {},
): Measurement {
  return {
    property,
    direction,
    value,
    unit,
    plus_minus: null,
    low: null,
    high: null,
    approximate: false,
    made: null,
    standard: null,
    source: "ofdb",
    ...extra,
  };
}

export const cotton: Color = {
  id: "polyterra-white",
  origin: "ofdb",
  name: "Cotton White",
  hex: "#F2F0EA",
  hexes: [],
  transmission_distance: null,
  lab: null,
  ral: null,
  pantone: null,
  traits: [],
  discontinued: false,
  sizes: [],
  sources: { hex: "ofdb" },
};

const charcoal: Color = {
  ...cotton,
  id: "polyterra-black",
  name: "Charcoal Black",
  hex: "#1B1B1B",
  transmission_distance: 1.5,
  lab: [10.2, -0.4, 0.3],
  ral: "9004 Signal black",
  traits: ["matte"],
  sizes: [
    {
      weight: 1000,
      diameter: 1.75,
      refill: false,
      empty_spool_weight: 145,
      barcode: "6938936716204",
      sku: "PA02001",
      spool: { outer_diameter: 200, width: 67, hole_diameter: 53 },
      stores: [{ store: "Polymaker", url: "https://example.com/buy/black" }],
      sources: { empty_spool_weight: "ofdb", barcode: "openprinttag", sku: "openprinttag", spool: "ofdb" },
    },
    {
      weight: 1000,
      diameter: 1.75,
      refill: true,
      empty_spool_weight: null,
      barcode: null,
      sku: "PA02101",
      spool: null,
      stores: [{ store: "3DJake", url: "https://example.com/jake/black" }],
      sources: { sku: "ofdb" },
    },
  ],
  sources: { hex: "ofdb", transmission_distance: "ofdb", lab: "openprinttag", ral: "openprinttag", traits: "ofdb" },
};

export const polyterra: FilamentPage = {
  attribution,
  owned: { "polyterra-black": 1 },
  filament: {
    id: "polymaker-polyterra-pla",
    origin: "ofdb",
    brand: { id: "polymaker", name: "Polymaker" },
    name: "PolyTerra PLA",
    material: "PLA",
    type: {
      id: "pla",
      name: "PLA",
      base: "PLA",
      trait: null,
      values: {
        nozzle: {
          default: { min: 190, max: 220 },
          usual: { min: 190, max: 230 },
          from_type: { id: "pla", name: "PLA" },
          source: "table",
          url: "https://example.com/pla-guide",
          count: null,
          level: null,
        },
        chamber: {
          default: null,
          usual: null,
          from_type: { id: "pla", name: "PLA" },
          source: "table",
          url: "https://example.com/pla-guide",
          count: null,
          level: null,
        },
      },
    },
    diameters: [1.75],
    diameter_tolerance: 0.02,
    density: 1.32,
    nozzle: { min: 190, max: 230 },
    bed: { min: 25, max: 60 },
    chamber: null,
    drying: { temperature: 55, hours: 6 },
    fan: { min: 80, max: 100 },
    max_flow: 21,
    print_speed: null,
    enclosure: "not_needed",
    min_nozzle: 0.4,
    shore_hardness: null,
    made_of: null,
    data_sheet_url: "https://example.com/polyterra.pdf",
    safety_sheet_url: "https://example.com/polyterra-sds.pdf",
    errata: [],
    datasheet: [
      result("tensile_strength", "XY", 52, "MPa", { standard: "ISO 527" }),
      result("tensile_strength", "Z", 30, "MPa", { standard: "ISO 527" }),
      result("impact_strength_notched", "XY", 4.2, "kJ/m2"),
      result("vicat_softening", null, 61, "°C"),
      result("water_absorption", null, 0.4, "%"),
    ],
    discontinued: false,
    sources: {
      nozzle: "ofdb",
      bed: "ofdb",
      drying: "ofdb",
      fan: "ofdb",
      max_flow: "openprinttag",
      enclosure: "ofdb",
      min_nozzle: "ofdb",
      density: "ofdb",
      diameter_tolerance: "ofdb",
      data_sheet_url: "ofdb",
      safety_sheet_url: "ofdb",
      datasheet: "ofdb",
    },
    colors: [charcoal, cotton],
    sizes: [
      {
        weight: 1000,
        diameter: 1.75,
        refill: false,
        empty_spool_weight: 145,
        spool: { outer_diameter: 200, width: 67, hole_diameter: 53 },
        stores: ["Polymaker"],
        sources: { empty_spool_weight: "ofdb", spool: "ofdb" },
      },
    ],
  },
};

export const charcoalPage: ColorPage = { attribution, filament: polyterra.filament, color: charcoal, owned: 1 };

const amarelo: Color = { ...cotton, id: "fixture-amarelo", name: "Amarelo", hex: "#FFC946" };
const jabuticaba: Color = { ...cotton, id: "fixture-jabuticaba", name: "Jabuticaba", hex: "#472970" };

export const threeDFila: FilamentPage = {
  attribution,
  filament: {
    ...polyterra.filament,
    id: "fixture-3d-fila-pla",
    brand: { id: "fixture-3d-fila", name: "3D Fila" },
    name: "PLA",
    colors: [amarelo, jabuticaba],
  },
  owned: {},
  localized_names: { [amarelo.id]: "Yellow" },
};

export const amareloPage: ColorPage = {
  attribution,
  filament: threeDFila.filament,
  color: amarelo,
  owned: 0,
  localized_name: "Yellow",
};
