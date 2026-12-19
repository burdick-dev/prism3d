import type { OnOrderSpool } from "../data/on-order";
import type { Shelf, Spool } from "../data/spools";
import { places } from "./place-fixtures";
import { shelf, spool12 } from "./spool-fixtures";

/** Bambu Lab PLA Basic in Jade White, from order BL-10482. */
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

/** Sold as Ocean Blue, which no catalog color matched, on the same order. */
export const ocean: OnOrderSpool = {
  ...jade,
  id: "order-2",
  code: "P7Q3K",
  color: null,
  filament: null,
  to_choose: "Ocean Blue",
};

/** On another order, from another store, with nothing known about the purchase. */
export const other: OnOrderSpool = {
  ...jade,
  id: "order-3",
  code: "Z8RTM",
  seller: null,
  order_number: null,
  bought_on: null,
  currency: null,
};

export const ordered = [jade, ocean, other];

export const orderedShelf: Shelf = { ...shelf, counts: { ...shelf.counts, on_order: ordered.length } };

/** Ocean Blue's page while it is on order. */
export const oceanPage: Spool = {
  ...spool12,
  code: "P7Q3K",
  custom: false,
  color: null,
  filament: null,
  datasheet: [],
  to_choose: "Ocean Blue",
  place: null,
  home: null,
  on_order: true,
  seller: "Bambu Lab",
  order_number: "BL-10482",
};

export const routes = {
  "GET /api/filament/spools": { body: orderedShelf },
  "GET /api/filament/spools/used-up": { body: { spools: [] } },
  "GET /api/filament/spools/on-order": { body: { spools: ordered } },
  "GET /api/filament/places": { body: places },
};
