import type { Measurement } from "../data/catalog";
import type { Spool } from "../data/spools";
import { useFilament } from "../data/use-catalog";
import { Datasheet } from "../filament-page/datasheet";
import "../filament-page/filament-page.css";
import "./spool-datasheet.css";

/**
 * The spool's data sheet results, from its own copy of the catalog. A linked spool adds the links
 * to its filament's data and safety sheets, which are not copied, from its catalog page, and shows
 * nothing until that page is read. A custom spool has no catalog page, so no sheet links.
 */
export function SpoolDatasheet({ spool }: { spool: Spool }) {
  const filament = spool.filament;
  if (!filament) return null;
  if (spool.custom || !filament.id) {
    const sheet = { brand: { id: "", name: filament.brand }, data_sheet_url: null, safety_sheet_url: null };
    return <Datasheet filament={{ ...sheet, datasheet: spool.datasheet }} />;
  }
  return <LinkedDatasheet filamentId={filament.id} datasheet={spool.datasheet} />;
}

function LinkedDatasheet({ filamentId, datasheet }: { filamentId: string; datasheet: Measurement[] }) {
  const { page } = useFilament(filamentId);
  return page ? <Datasheet filament={{ ...page.filament, datasheet }} /> : null;
}
