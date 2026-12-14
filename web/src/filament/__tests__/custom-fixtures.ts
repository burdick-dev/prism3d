// A spool's own values, and a custom spool, shaped like the filament service's answers.
import type { SpoolValues, Values } from "../data/spool-details";
import type { Spool } from "../data/spools";
import { polyterra } from "./fixtures";
import { spool12 } from "./spool-fixtures";

const size = { weight: 1000, diameter: 1.75, refill: false, empty_spool_weight: 145 };

/** Spool K7Q2M's copy of the catalog: Polymaker PolyTerra PLA in Aqua Blue. */
export const copy12: Values = {
  brand: "Polymaker",
  filament: {
    name: "PolyTerra PLA",
    material: "PLA",
    diameters: [1.75],
    density: 1.32,
    nozzle: { min: 190, max: 230 },
    bed: { min: 25, max: 60 },
    chamber: null,
    drying: { temperature: 55, hours: 6 },
    datasheet: polyterra.filament.datasheet,
  },
  color: { name: "Aqua Blue", hex: "#5EBDDB", hexes: [], transmission_distance: 1.5 },
  sizes: [size],
  size,
};

/** K7Q2M with its bed set to 50–60 °C on the spool. */
export const values12: SpoolValues = {
  custom: false,
  values: { ...copy12, filament: { ...copy12.filament, bed: { min: 50, max: 60 } } },
  copy: copy12,
  yours: ["filament.bed"],
};

/** Spool D4GKR: a custom spool of a color the catalog lacks. */
export const custom4: Spool = {
  ...spool12,
  id: "spool-4",
  code: "D4GKR",
  custom: true,
  color: { id: "", name: "Dark Gray", hex: "#4A4A4A", hexes: [], transmission_distance: 3.2 },
  filament: { ...spool12.filament, id: "", brand: "ELEGOO", name: "PLA Sparkle", density: 1.24 } as Spool["filament"],
  seller: "Elegoo store",
  order_number: null,
  price: "19.99",
};

export const values4: SpoolValues = {
  custom: true,
  values: {
    ...copy12,
    brand: "ELEGOO",
    filament: { ...copy12.filament, name: "PLA Sparkle", density: 1.24 },
    color: { name: "Dark Gray", hex: "#4A4A4A", hexes: [], transmission_distance: 3.2 },
    sizes: [],
    size: { ...size, empty_spool_weight: 165 },
  },
  copy: copy12,
  yours: [],
};
