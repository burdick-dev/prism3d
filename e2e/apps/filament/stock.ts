import { charcoalPage } from "../../../web/src/filament/__tests__/fixtures";
import { spool12 } from "../../../web/src/filament/__tests__/spool-fixtures";
import type { ListedSpool, Shelf, Spool } from "../../../web/src/filament/data/spools";
import { emptyStock } from "./api";

export const librarySpool: Spool = {
  ...spool12,
  color: charcoalPage.color,
  remaining_grams: 1000,
  seller: "Fixture Store",
  lot: null,
  place: null,
  home: null,
  tags: [],
  history: [],
};

export function stockWith(spools: ListedSpool[]): Shelf {
  return {
    ...emptyStock,
    counts: { ...emptyStock.counts, spools: spools.length },
    groups: [{ filament: librarySpool.filament, spools }],
  };
}
