import type { OnOrderSpool } from "../../data/on-order";
import type { PlaceCard } from "../../data/places";

export const jade: OnOrderSpool = {
  id: "order-1",
  code: "J4DWT",
  color: { id: "jade", name: "Jade White", hex: "e8eee8", hexes: [], transmission_distance: null },
  filament: {
    id: "bambu-pla-basic",
    brand: "Bambu Lab",
    name: "PLA Basic",
    material: "PLA",
    diameters: [1.75],
    drying: null,
  },
  to_choose: null,
  starting_grams: 1000,
  price: 24,
  currency: "USD",
  bought_on: "2026-12-18",
  seller: "Bambu Lab",
  order_number: "BL-10482",
};

export const ocean: OnOrderSpool = {
  ...jade,
  id: "order-2",
  code: "P7Q3K",
  color: null,
  filament: null,
  to_choose: "Ocean Blue",
};

export const other: OnOrderSpool = {
  ...jade,
  id: "order-3",
  code: "Z8RTM",
  seller: null,
  order_number: null,
  bought_on: null,
  currency: null,
};

export const shelf: PlaceCard = {
  code: "R7K",
  name: "Shelf A",
  kind: "shelf",
  columns: 3,
  rows: 2,
  dehumidifier: false,
  position: 0,
  printer: null,
  label: null,
  unit_model: null,
  positions: null,
  attached: false,
  last_dried: null,
  reported: [],
  notes: [],
  spools: [],
};
export const cabinet: PlaceCard = {
  ...shelf,
  code: "C5R",
  name: "Dry cabinet",
  kind: "cabinet",
  columns: 1,
  rows: 3,
};
export const ams: PlaceCard = {
  ...shelf,
  code: "F9J",
  name: "H2D Workshop A",
  kind: "ams",
  columns: null,
  rows: null,
  positions: 4,
  attached: true,
  printer: { id: "H2D", name: "H2D Workshop", model: "H2D", offline: false },
};
export const holder: PlaceCard = { ...ams, code: "H7L", name: "H2D External left", kind: "external", positions: null };
export const places = [shelf, cabinet, ams, holder];
