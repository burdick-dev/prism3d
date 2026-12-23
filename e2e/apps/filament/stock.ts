import { charcoalPage } from "../../../apps/filament/web/src/catalog/__tests__/fixtures";
import type { ListedSpool, Shelf, Spool } from "../../../apps/filament/web/src/data/spools";
import { listed } from "../../../apps/filament/web/src/my-spools/__tests__/fixtures";
import { emptyStock } from "./api";

export const librarySpool: Spool = {
  ...listed("K7Q2M", "Charcoal Black"),
  color: charcoalPage.color,
  custom: false,
  filament: {
    id: "polymaker-polyterra-pla",
    brand: "Polymaker",
    name: "PolyTerra PLA",
    material: "PLA",
    diameters: [1.75],
    drying: { temperature: 55, hours: 6 },
    density: 1.32,
  },
  datasheet: [],
  bought_as: "spool",
  holder: null,
  bought_on: null,
  seller: "Fixture Store",
  order_number: null,
  price: null,
  currency: null,
  lot: null,
  notes: null,
  added_at: "2026-01-02T14:02:15Z",
  archived_at: null,
  removed_at: null,
  on_order: false,
  archive_reason: null,
  home: null,
  tags: [],
  drying: [],
  prints: [],
  history: [],
};

export function stockWith(spools: ListedSpool[]): Shelf {
  return {
    ...emptyStock,
    counts: { ...emptyStock.counts, spools: spools.length },
    groups: [{ filament: librarySpool.filament, spools }],
  };
}
