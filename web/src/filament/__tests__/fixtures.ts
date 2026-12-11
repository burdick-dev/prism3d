// Catalogue answers shaped like the filament service's, for the filament app's tests.
import type { Card, FilamentPage, Overview, Page } from "../data/catalogue";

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
  colours: ["red", "orange", "yellow", "green", "blue", "purple", "black", "white", "grey"],
};

export function card(id: string, name: string, extra: Partial<Card> = {}): Card {
  return {
    id,
    brand: "Polymaker",
    name,
    material: "PLA",
    diameters: [1.75],
    colour_count: 28,
    swatches: ["#ff0000", "#00ff00", "#0000ff", "#ffffff", "#000000", "#888888", "#ffcc00", "#cc00ff"],
    nozzle: { min: 190, max: 230 },
    bed: { min: 25, max: 60 },
    drying: { temperature: 55, hours: 6 },
    discontinued: false,
    owned: 0,
    ...extra,
  };
}

export function page(cards: Card[], total = cards.length, offset = 0): Page {
  return { attribution, total, offset, filaments: cards };
}

export const polyterra: FilamentPage = {
  attribution,
  owned: { "polyterra-black": 1 },
  filament: {
    id: "polymaker-polyterra-pla",
    brand: { id: "polymaker", name: "Polymaker" },
    name: "PolyTerra PLA",
    material: "PLA",
    diameters: [1.75],
    density: 1.32,
    nozzle: { min: 190, max: 230 },
    bed: { min: 25, max: 60 },
    drying: { temperature: 55, hours: 6 },
    data_sheet_url: "https://example.com/polyterra.pdf",
    discontinued: false,
    colours: [
      {
        id: "polyterra-black",
        name: "Charcoal Black",
        hex: "#1b1b1b",
        hexes: [],
        transmission_distance: 1.5,
        traits: ["matte"],
        discontinued: false,
        sizes: [
          {
            weight: 1000,
            diameter: 1.75,
            refill: false,
            empty_spool_weight: 145,
            barcode: null,
            stores: [{ store: "Polymaker", url: "https://example.com/buy/black" }],
          },
        ],
      },
      {
        id: "polyterra-white",
        name: "Cotton White",
        hex: "#f2f0ea",
        hexes: [],
        transmission_distance: null,
        traits: ["matte"],
        discontinued: false,
        sizes: [],
      },
    ],
    sizes: [{ weight: 1000, diameter: 1.75, refill: false, empty_spool_weight: 145, stores: ["Polymaker"] }],
  },
};
